use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyTuple},
};
use std::collections::BTreeSet;

const SINO: [&str; 10] = ["", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
const NATIVE: [&str; 11] = [
    "", "한", "두", "세", "네", "다섯", "여섯", "일곱", "여덟", "아홉", "열",
];
fn read_digits(digits: &str) -> String {
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return "영".into();
    }
    for (size, unit) in [(8, "억"), (4, "만"), (3, "천"), (2, "백"), (1, "십")] {
        if digits.len() > size {
            let (q, r) = digits.split_at(digits.len() - size);
            let mut text = if q == "1" {
                String::new()
            } else {
                read_digits(q)
            };
            text.push_str(unit);
            if !r.trim_matches('0').is_empty() {
                text.push_str(&read_digits(r));
            }
            return text;
        }
    }
    SINO[(digits.as_bytes()[0] - b'0') as usize].into()
}
#[pyfunction]
fn sino_reading(n: &Bound<'_, PyAny>) -> PyResult<String> {
    let s = n.str()?.to_str()?.to_owned();
    if s.starts_with('-') {
        return Err(pyo3::exceptions::PyKeyError::new_err(-1));
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) || s.is_empty() {
        return Err(pyo3::exceptions::PyTypeError::new_err("expected integer"));
    }
    Ok(read_digits(&s))
}
fn native_digits(digits: &str) -> String {
    match digits.parse::<usize>() {
        Ok(n @ 1..=10) => NATIVE[n].into(),
        Ok(n @ 11..=19) => format!("열{}", NATIVE[n - 10]),
        Ok(20) => "스무".into(),
        _ => read_digits(digits),
    }
}
#[pyfunction]
fn native_reading(n: &Bound<'_, PyAny>) -> PyResult<String> {
    let v = sino_reading(n)?;
    if let Ok(k @ 1..=20) = n.extract::<usize>() {
        return Ok(native_digits(&k.to_string()));
    }
    Ok(v)
}
fn native_value(token: &str) -> Option<usize> {
    if matches!(token, "스무" | "스물") {
        Some(20)
    } else {
        NATIVE.iter().position(|s| *s == token).filter(|n| *n > 0)
    }
}
#[pyfunction]
fn _compound_native_number(token: &str) -> Option<usize> {
    for (prefix, base) in [("스물", 20), ("열", 10)] {
        if let Some(rest) = token.strip_prefix(prefix) {
            return Some(base + native_value(rest).unwrap_or(0));
        }
    }
    None
}
#[pyfunction]
fn _parse_sino_number(token: &str) -> Option<usize> {
    let (mut sum, mut cur) = (0, 0);
    for ch in token.chars() {
        let unit = match ch {
            '십' => 10,
            '백' => 100,
            '천' => 1000,
            _ => {
                cur = SINO.iter().position(|s| *s == ch.to_string())?;
                continue;
            }
        };
        sum += cur.max(1) * unit;
        cur = 0;
    }
    (sum + cur > 0).then_some(sum + cur)
}
#[pyfunction]
fn _parse_hangul_number(tok: &str) -> Option<usize> {
    native_value(tok)
        .or_else(|| _compound_native_number(tok))
        .or_else(|| _parse_sino_number(tok))
}
fn string(value: &Bound<'_, PyAny>) -> PyResult<String> {
    if value.is_truthy()? {
        value.str()?.extract()
    } else {
        Ok(String::new())
    }
}
#[pyfunction]
fn has_ascii_alpha(text: &Bound<'_, PyAny>) -> PyResult<bool> {
    Ok(string(text)?.bytes().any(|c| c.is_ascii_alphabetic()))
}
#[pyfunction]
fn unknown_ascii_terms(text: &Bound<'_, PyAny>) -> PyResult<Vec<String>> {
    let re = text
        .py()
        .import("hiob_platform.pronunciation")?
        .getattr("ASCII_TOKEN_RE")?;
    let terms: BTreeSet<String> = re
        .call_method1("findall", (string(text)?,))?
        .extract::<Vec<String>>()?
        .into_iter()
        .collect();
    Ok(terms.into_iter().collect())
}
#[pyfunction]
fn _raw_override_pairs<'p>(overrides: &Bound<'p, PyAny>) -> PyResult<Bound<'p, PyList>> {
    let py = overrides.py();
    if let Ok(d) = overrides.cast::<PyDict>() {
        return Ok(d.items());
    }
    let pairs = PyList::empty(py);
    if let Ok(l) = overrides.cast::<PyList>() {
        for item in l.iter() {
            if let Ok(d) = item.cast::<PyDict>() {
                let field = |keys: [&str; 3]| -> PyResult<Bound<'p, PyAny>> {
                    let mut last = py.None().into_bound(py);
                    for key in keys {
                        last = d.call_method1("get", (key,))?;
                        if last.is_truthy()? {
                            break;
                        }
                    }
                    Ok(last)
                };
                pairs.append((
                    field(["source", "from", "term"])?,
                    field(["replacement", "to", "pronunciation"])?,
                ))?;
            }
        }
    }
    Ok(pairs)
}
#[pyfunction]
fn _normalized_override_pair(
    source: &Bound<'_, PyAny>,
    replacement: &Bound<'_, PyAny>,
) -> PyResult<Option<(String, String)>> {
    let a = string(source)?.trim().to_owned();
    let b = string(replacement)?.trim().to_owned();
    Ok((!a.is_empty() && !b.is_empty()).then_some((a, b)))
}
#[pyfunction]
fn _override_pairs(overrides: &Bound<'_, PyAny>) -> PyResult<Vec<(String, String)>> {
    let mut out = vec![];
    for pair in _raw_override_pairs(overrides)?.iter() {
        if let Some(v) = _normalized_override_pair(&pair.get_item(0)?, &pair.get_item(1)?)? {
            out.push(v);
        }
    }
    out.sort_by_key(|(k, _)| std::cmp::Reverse(k.chars().count()));
    Ok(out)
}
#[pyfunction]
fn _apply_overrides(text: &str, overrides: &Bound<'_, PyAny>) -> PyResult<String> {
    let re = overrides.py().import("re")?;
    let mut text = text.to_owned();
    for (source, repl) in _override_pairs(overrides)? {
        if source.bytes().any(|c| c.is_ascii_alphabetic()) {
            let pattern = format!(
                "(?<![A-Za-z0-9_-]){}(?![A-Za-z0-9_-])",
                re.call_method1("escape", (source,))?.str()?
            );
            text = re
                .call_method1("sub", (pattern, repl, text, 0, re.getattr("IGNORECASE")?))?
                .extract()?;
        } else {
            text = text.replace(&source, &repl);
        }
    }
    Ok(text)
}
fn replace(py: Python<'_>, pattern: &str, text: &str) -> PyResult<String> {
    let module = py.import("hiob_platform.pronunciation")?;
    let regex = module.getattr(pattern)?;
    let mut out = String::new();
    let mut chars = text.chars();
    let mut last = 0;
    for m in regex.call_method1("finditer", (text,))?.try_iter()? {
        let m = m?;
        let start: usize = m.call_method0("start")?.extract()?;
        let end: usize = m.call_method0("end")?.extract()?;
        out.extend(chars.by_ref().take(start - last));
        for _ in start..end {
            chars.next();
        }
        last = end;
        let a: String = m.call_method1("group", (1,))?.extract()?;
        let b: String = m.call_method1("group", (2,))?.extract()?;
        let digits = |s: &str| -> PyResult<String> {
            py.import("builtins")?
                .call_method1("int", (s.replace(",", ""),))?
                .str()?
                .extract()
        };
        match pattern {
            "_HANGUL_NUM_RE" => {
                if let Some(n) = _parse_hangul_number(&a) {
                    out.push_str(&format!("{n}{b}"));
                } else {
                    out.push_str(m.call_method1("group", (0,))?.extract::<String>()?.as_str());
                }
            }
            "_STANDARD_CODE_RE" => out.push_str(&format!("{a} {}", read_digits(&digits(&b)?))),
            "_NATIVE_UNIT_RE" if b != "개월" => {
                out.push_str(&format!("{} {b}", native_digits(&digits(&a)?)))
            }
            _ => out.push_str(&format!(
                "{}{}",
                read_digits(&digits(&a)?),
                if b == "%" { "퍼센트" } else { &b }
            )),
        }
    }
    out.extend(chars);
    Ok(out)
}
#[pyfunction]
fn caption_numerals_to_digits(text: &Bound<'_, PyAny>) -> PyResult<String> {
    replace(text.py(), "_HANGUL_NUM_RE", &string(text)?)
}
#[pyfunction]
fn tts_numeral_reading(text: &Bound<'_, PyAny>) -> PyResult<String> {
    replace(
        text.py(),
        "_NATIVE_UNIT_RE",
        &replace(text.py(), "_SINO_UNIT_RE", &string(text)?)?,
    )
}
#[pyfunction(signature=(text,overrides=None))]
fn normalize_korean_pronunciation(
    text: &Bound<'_, PyAny>,
    overrides: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    let py = text.py();
    let module = py.import("hiob_platform.pronunciation")?;
    let re = py.import("re")?;
    let mut value = tts_numeral_reading(
        caption_numerals_to_digits(text)?
            .into_pyobject(py)?
            .as_any(),
    )?;
    for pair in module.getattr("_TERM_REPLACEMENTS")?.try_iter()? {
        let pair = pair?;
        value = pair
            .get_item(0)?
            .call_method1("sub", (pair.get_item(1)?, value))?
            .extract()?;
    }
    value = replace(py, "_STANDARD_CODE_RE", &value)?;
    let cta = if value.contains("문의") {
        "지금 문의"
    } else {
        "지금 신청"
    };
    value = re
        .call_method1(
            "sub",
            (r"\bCTA\b", cta, value, 0, re.getattr("IGNORECASE")?),
        )?
        .extract()?;
    if let Some(overrides) = overrides {
        _apply_overrides(&value, overrides)
    } else {
        Ok(value)
    }
}
#[pyfunction(signature=(lines,overrides=None))]
fn normalize_script_lines(
    lines: &Bound<'_, PyAny>,
    overrides: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<String>> {
    lines
        .try_iter()?
        .map(|line| {
            Ok(normalize_korean_pronunciation(&line?, overrides)?
                .trim()
                .into())
        })
        .collect()
}
#[pymodule]
fn pronunciation(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.setattr("__name__", "hiob_platform.pronunciation")?;
    let py = m.py();
    let re = py.import("re")?;
    for (key, pattern) in [
        ("ASCII_ALPHA_RE", r#"[A-Za-z]"#),
        ("ASCII_TOKEN_RE", r#"\b[A-Za-z][A-Za-z0-9_-]*\b"#),
        (
            "_STANDARD_CODE_RE",
            r#"(오이시디|아이에스오|아이이씨|케이씨)\s*(\d{2,5})\b"#,
        ),
        (
            "_SINO_UNIT_RE",
            r#"(\d[\d,]*)\s*(초|분|년|월(?!요일)|원|퍼센트|%|배|회|미터|킬로|리터)"#,
        ),
        (
            "_NATIVE_UNIT_RE",
            r#"(\d[\d,]*)\s*(개월|개|명|번(?!호)|살|마리|잔|병|장|곡|시간)"#,
        ),
        (
            "_HANGUL_NUM_RE",
            r#"((?:[일이삼사오육칠팔구]?[십백천])+[일이삼사오육칠팔구]?|[일이삼사오육칠팔구십]|스무|스물[한두세네]?|열[한두세네다섯여섯일곱여덟아홉]?|[한두세네]|다섯|여섯|일곱|여덟|아홉)\s*(초|분|년|원|퍼센트|배|회|개월|개|명|번|살|마리|잔|병|장|곡|시간)"#,
        ),
    ] {
        m.add(key, re.call_method1("compile", (pattern,))?)?;
    }
    let pairs = PyList::empty(py);
    for (pat, repl, flags) in [
        (r#"\bhi[-\s]?ob\b"#, "히옵", 34),
        (r#"\breels\b"#, "릴스", 34),
        (r#"\bOECD\b"#, "오이시디", 32),
        (r#"\bISO\b"#, "아이에스오", 32),
        (r#"\bIEC\b"#, "아이이씨", 32),
        (r#"\bKC\b"#, "케이씨", 32),
    ] {
        pairs.append((re.call_method1("compile", (pat, flags))?, repl))?;
    }
    m.add("_TERM_REPLACEMENTS", PyTuple::new(py, pairs.iter())?)?;
    m.add_function(wrap_pyfunction!(has_ascii_alpha, m)?)?;
    m.add_function(wrap_pyfunction!(unknown_ascii_terms, m)?)?;
    m.add_function(wrap_pyfunction!(_raw_override_pairs, m)?)?;
    m.add_function(wrap_pyfunction!(_normalized_override_pair, m)?)?;
    m.add_function(wrap_pyfunction!(_override_pairs, m)?)?;
    m.add_function(wrap_pyfunction!(_apply_overrides, m)?)?;
    m.add_function(wrap_pyfunction!(normalize_korean_pronunciation, m)?)?;
    m.add_function(wrap_pyfunction!(sino_reading, m)?)?;
    m.add_function(wrap_pyfunction!(native_reading, m)?)?;
    m.add_function(wrap_pyfunction!(tts_numeral_reading, m)?)?;
    m.add_function(wrap_pyfunction!(_compound_native_number, m)?)?;
    m.add_function(wrap_pyfunction!(_parse_sino_number, m)?)?;
    m.add_function(wrap_pyfunction!(_parse_hangul_number, m)?)?;
    m.add_function(wrap_pyfunction!(caption_numerals_to_digits, m)?)?;
    m.add_function(wrap_pyfunction!(normalize_script_lines, m)?)?;
    Ok(())
}
