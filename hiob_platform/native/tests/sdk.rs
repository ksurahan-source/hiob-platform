use pyo3::{
    exceptions::PyAssertionError,
    types::{PyAny, PyList, PySet, PyTuple},
};
use pyo3::{prelude::*, types::PyDict};
use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
    rc::Rc,
};

struct Replay {
    steps: RefCell<VecDeque<Py<PyAny>>>,
    db: Py<PyAny>,
    query: Py<PyAny>,
    rpc: Py<PyAny>,
    storage: Py<PyAny>,
    bucket: Py<PyAny>,
}

impl Replay {
    fn unpack<'p>(&self, value: Bound<'p, PyAny>) -> PyResult<Bound<'p, PyAny>> {
        let py = value.py();
        if let Ok(dict) = value.cast::<PyDict>() {
            if let Some(class) = dict.get_item("$dataclass")? {
                let typ = py
                    .import(class.get_item(0)?.extract::<String>()?)?
                    .getattr(class.get_item(1)?.extract::<String>()?)?;
                let kw = self.unpack(class.get_item(2)?)?.cast_into::<PyDict>()?;
                return typ.call((), Some(&kw));
            }
            if let Some(bytes) = dict.get_item("$bytes")? {
                return py.import("builtins")?.call_method1("bytes", (bytes,));
            }
            if let Some(text) = dict.get_item("$bad_str")? {
                let obj = py.import("unittest.mock")?.getattr("MagicMock")?.call0()?;
                obj.getattr("__str__")?.setattr("return_value", text)?;
                return Ok(obj);
            }
            if dict.contains("$object")? {
                return py.import("builtins")?.call_method0("object");
            }
            if let Some(key) = dict.get_item("$fixture")? {
                let object = match key.extract::<String>()?.as_str() {
                    "client" => &self.db,
                    "rpc" => &self.rpc,
                    "query" => &self.query,
                    "bucket" => &self.bucket,
                    x => return Err(PyAssertionError::new_err(format!("unknown fixture {x}"))),
                };
                return Ok(object.bind(py).clone());
            }
            if let Some(entries) = dict.get_item("$tuple")? {
                let list = self.unpack(entries)?.cast_into::<PyList>()?;
                return Ok(list.to_tuple().into_any());
            }
            if let Some(row) = dict.get_item("$data")? {
                let args = PyDict::new(py);
                args.set_item("data", self.unpack(row)?)?;
                return py
                    .import("types")?
                    .call_method("SimpleNamespace", (), Some(&args));
            }
            if let Some(entries) = dict.get_item("$set")? {
                let out = PySet::empty(py)?;
                for e in entries.try_iter()? {
                    out.add(self.unpack(e?)?)?;
                }
                return Ok(out.into_any());
            }
            let result = PyDict::new(py);
            if let Some(entries) = dict.get_item("$pairs")? {
                for e in entries.try_iter()? {
                    let pair = e?;
                    result.set_item(
                        self.unpack(pair.get_item(0)?)?,
                        self.unpack(pair.get_item(1)?)?,
                    )?;
                }
            } else {
                for (k, v) in dict {
                    result.set_item(k, self.unpack(v)?)?;
                }
            }
            return Ok(result.into_any());
        }
        if let Ok(list) = value.cast::<PyList>() {
            let out = PyList::empty(py);
            for v in list.iter() {
                out.append(self.unpack(v)?)?;
            }
            return Ok(out.into_any());
        }
        Ok(value)
    }
    fn args<'p>(&self, step: &Bound<'p, PyAny>) -> PyResult<Bound<'p, PyTuple>> {
        self.unpack(step.get_item("args")?)?
            .cast_into::<PyList>()
            .map(|l| l.to_tuple())
            .map_err(Into::into)
    }
}

#[pyclass(unsendable)]
struct Call {
    name: String,
    replay: Rc<Replay>,
}
#[pymethods]
impl Call {
    #[pyo3(signature=(*args,**kwargs))]
    fn __call__<'p>(
        &self,
        py: Python<'p>,
        args: &Bound<'p, PyTuple>,
        kwargs: Option<&Bound<'p, PyDict>>,
    ) -> PyResult<Bound<'p, PyAny>> {
        let step = self.replay.steps.borrow_mut().pop_front().ok_or_else(|| {
            PyAssertionError::new_err(format!("unexpected call to {}", self.name))
        })?;
        let step = step.bind(py);
        let name: String = step.get_item("call")?.extract()?;
        let expected = self.replay.args(step)?;
        let kw = self.replay.unpack(step.get_item("kwargs")?)?;
        // SQL IN membership is independent of the order of the input collection.
        let same_args = if name == "query.in_" && args.len() == 2 && expected.len() == 2 {
            let sort = py.import("builtins")?.getattr("sorted")?;
            args.get_item(0)?.eq(expected.get_item(0)?)?
                && sort
                    .call1((args.get_item(1)?,))?
                    .eq(sort.call1((expected.get_item(1)?,))?)?
        } else {
            args.eq(expected)?
        };
        if name != self.name
            || !same_args
            || !kwargs.cloned().unwrap_or_else(|| PyDict::new(py)).eq(kw)?
        {
            return Err(PyAssertionError::new_err(format!(
                "unexpected {} instead of {name} with fixture arguments",
                self.name
            )));
        }
        if let Ok(raises) = step.get_item("raises") {
            let typ: String = raises.get_item(0)?.extract()?;
            return Err(PyErr::from_value(
                py.import("builtins")?
                    .getattr(typ)?
                    .call1((raises.get_item(1)?,))?,
            ));
        }
        self.replay.unpack(step.get_item("return")?)
    }
}

#[test]
fn sdk_contract_cases() -> PyResult<()> {
    Python::attach(|py| {
        let cases = py
            .import("json")?
            .call_method1("loads", (include_str!("fixtures/team.json"),))?;
        let production = py
            .import("json")?
            .call_method1("loads", (include_str!("fixtures/production.json"),))?;
        cases.call_method1("extend", (production,))?;
        cases.call_method1(
            "extend",
            (py.import("json")?
                .call_method1("loads", (include_str!("fixtures/assets.json"),))?,),
        )?;
        let ns = py.import("types")?.getattr("SimpleNamespace")?;
        let mock = py.import("unittest.mock")?.getattr("patch")?;
        for case in cases.try_iter()? {
            let case = case?;
            let module: String = case.get_item("module")?.extract()?;
            let name: String = case.get_item("function")?.extract()?;
            let label = case.get_item("case")?.str()?.to_string();
            let target = py.import(format!("hiob_platform.{module}"))?;
            let db = ns.call0()?;
            let query_class = py.import("builtins")?.call_method1(
                "type",
                (
                    "Query",
                    (py.import("builtins")?.getattr("object")?,),
                    PyDict::new(py),
                ),
            )?;
            let query = query_class.call0()?;
            let storage = ns.call0()?;
            db.setattr("storage", &storage)?;
            let rpc = ns.call0()?;
            let steps = case.get_item("io")?.cast_into::<PyList>()?;
            let mut methods = BTreeSet::new();
            for s in steps.iter() {
                methods.insert(s.get_item("call")?.extract::<String>()?);
            }
            let replay = Rc::new(Replay {
                steps: RefCell::new(steps.iter().map(|x| x.unbind()).collect()),
                db: db.unbind(),
                query: query.unbind(),
                rpc: rpc.unbind(),
                storage: storage.unbind(),
                bucket: ns.call0()?.unbind(),
            });
            let mut patches = Vec::new();
            if let Ok(env) = case.get_item("env") {
                let patch =
                    mock.call_method1("dict", (py.import("os")?.getattr("environ")?, env))?;
                patch.call_method0("start")?;
                patches.push(patch);
            }
            for (k, v) in case.get_item("settings")?.cast::<PyDict>()?.iter() {
                let patch = mock.call_method1("object", (&target, k, v))?;
                patch.call_method0("start")?;
                patches.push(patch);
            }
            for method in methods {
                let (owner, field) = method.split_once('.').unwrap();
                let call = Py::new(
                    py,
                    Call {
                        name: method.clone(),
                        replay: replay.clone(),
                    },
                )?;
                if method == "query.not_" {
                    let property = py
                        .import("unittest.mock")?
                        .getattr("PropertyMock")?
                        .call0()?;
                    property.setattr("side_effect", call)?;
                    query_class.setattr("not_", property)?;
                    continue;
                }
                let receiver = match owner {
                    "db" => &replay.db,
                    "query" => &replay.query,
                    "rpc" => &replay.rpc,
                    "bucket" => &replay.bucket,
                    "storage" => &replay.storage,
                    "extract" => {
                        let overrides = PyDict::new(py);
                        overrides.set_item(field, call)?;
                        let patch =
                            mock.call_method1("dict", (target.getattr("EXTRACTORS")?, overrides))?;
                        patch.call_method0("start")?;
                        patches.push(patch);
                        continue;
                    }
                    "hook" => {
                        let scope = mock.call_method1("object", (&target, field, call))?;
                        scope.call_method0("start")?;
                        patches.push(scope);
                        continue;
                    }
                    _ => panic!("unknown method {method}"),
                };
                receiver.bind(py).setattr(field, call)?;
            }
            let args = replay.args(&case)?;
            let kw = replay
                .unpack(case.get_item("kwargs")?)?
                .cast_into::<PyDict>()?;
            let actual = target.call_method(&name, args, Some(&kw));
            for scope in patches {
                scope.call_method0("stop")?;
            }
            if query_class.getattr("__dict__")?.contains("not_")? {
                query_class.delattr("not_")?;
            }
            for receiver in [
                &replay.query,
                &replay.db,
                &replay.rpc,
                &replay.bucket,
                &replay.storage,
            ] {
                receiver
                    .bind(py)
                    .getattr("__dict__")?
                    .call_method0("clear")?;
            }
            if let Ok(expected) = case.get_item("raises") {
                let err = actual.unwrap_err();
                assert!(
                    err.is_instance(
                        py,
                        &py.import("builtins")?
                            .getattr(expected.get_item(0)?.extract::<String>()?)?
                    ),
                    "{label} {name}: {err}"
                );
                assert_eq!(
                    err.value(py).str()?.to_string(),
                    expected.get_item(1)?.extract::<String>()?,
                    "{name}"
                );
            } else {
                let value = actual
                    .map_err(|err| PyAssertionError::new_err(format!("{label} {name}: {err}")))?;
                assert!(
                    value.eq(replay.unpack(case.get_item("return")?)?)?,
                    "{label} {name}: {value}"
                );
            }
            assert!(
                replay.steps.borrow().is_empty(),
                "{label} {name}: missing storage interactions"
            );
        }
        Ok(())
    })
}
#[path = "parts/public.rs"]
mod public;
