# hiob-platform (발판)
Supabase 접근 SDK: client·storage·runs·role_artifacts·placement·brand_kit·notify.
- 의존: supabase. 아키텍처상 향후 hiob-core로 흡수.
- 모든 모달 워커가 DB/스토리지 글루로 사용.

SDK 구현과 회귀 테스트는 Rust로 관리한다. 기존 호출자는 CPython 3.11 이상에서 설치한 wheel을 통해 같은 SDK를 사용한다. Supabase와 HTTP 클라이언트는 기존 Python 배포판을 사용한다.

`./verify_build.sh`는 wheel을 빌드하고 설치한 뒤 Cargo 테스트를 실행한다. 테스트는 행성 간 역할 인계, DB 읽기·쓰기 순서, 음성 길이 보존, 패키지 동시 가져오기를 검증한다. 요청·응답 fixture는 기존 SDK 회귀 테스트에서 기록했으며 외부 요청은 테스트 대역으로 처리한다.
