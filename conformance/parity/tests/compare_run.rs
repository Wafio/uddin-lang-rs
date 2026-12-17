//! `parity compare-run` on a small set of result files that holds every kind of verdict it gives.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const GO: &str = r#"{"id":"equal","outcome":"ok","print_b64":"aGk="}
{"id":"not-ported","outcome":"ok","print_b64":"aGk="}
{"id":"print","outcome":"ok","print_b64":"aGk="}
{"id":"error-text","outcome":"error","error_class":"type","error":"one"}
{"id":"outcome","outcome":"ok","print_b64":"aGk="}
{"id":"truncated","outcome":"ok","print_b64":"aGk=","print_truncated":true}
{"id":"rejected-equal","outcome":"rejected","stage":"check","forbidden":["exec"],"error":"x"}
{"id":"rejected-differs","outcome":"rejected","stage":"check","forbidden":["exec"]}
{"id":"timing-equal","outcome":"ok","timing":true,"print_b64":"aGk="}
{"id":"timing-differs","outcome":"ok","timing":true}
{"id":"order-equal","outcome":"ok","order_sensitive":true,"print_b64":"YQpiCg=="}
{"id":"order-differs","outcome":"ok","order_sensitive":true,"print_b64":"YQpiCg=="}
{"id":"intended","outcome":"ok","print_b64":"aGk="}
{"id":"intended-no-defect","outcome":"ok","print_b64":"aGk="}
{"id":"intended-no-row","outcome":"ok","print_b64":"aGk="}
{"id":"intended-equal","outcome":"ok","print_b64":"aGk="}
{"id":"intended-wrong","outcome":"ok","print_b64":"aGk="}
{"id":"modulo","outcome":"error","error_class":"runtime","error":"integer divide by zero"}
{"id":"fault","outcome":"error","error_class":"runtime","error":"slice bounds out of range"}
{"id":"min-int","outcome":"ok","print_b64":"eC0K"}
{"id":"message-length","outcome":"limit","limit":"value_size","error":"short","print_b64":"aGk="}
"#;

const RUST: &str = r#"{"id":"equal","outcome":"ok","print_b64":"aGk="}
{"id":"not-ported","outcome":"unported"}
{"id":"print","outcome":"ok","print_b64":"aGkh"}
{"id":"error-text","outcome":"error","error_class":"type","error":"two"}
{"id":"outcome","outcome":"error","error_class":"type","error":"x"}
{"id":"truncated","outcome":"ok","print_b64":"aGk="}
{"id":"rejected-equal","outcome":"rejected","stage":"check","forbidden":["exec"],"error":"x"}
{"id":"rejected-differs","outcome":"rejected","stage":"check","forbidden":["open"]}
{"id":"timing-equal","outcome":"ok","print_b64":"b3RoZXI="}
{"id":"timing-differs","outcome":"error","error":"x"}
{"id":"order-equal","outcome":"ok","print_b64":"YgphCg=="}
{"id":"order-differs","outcome":"ok","print_b64":"YQpiCmMK"}
{"id":"intended","outcome":"error","error_class":"type","error":"boom"}
{"id":"intended-no-defect","outcome":"error","error_class":"type","error":"boom"}
{"id":"intended-no-row","outcome":"error","error_class":"type","error":"boom"}
{"id":"intended-equal","outcome":"ok","print_b64":"aGk="}
{"id":"intended-wrong","outcome":"ok","print_b64":"aGk="}
{"id":"modulo","outcome":"ok","print_b64":"MAo="}
{"id":"fault","outcome":"ok","print_b64":"MAo="}
{"id":"min-int","outcome":"ok","print_b64":"eC05MjIzMzcyMDM2ODU0Nzc1ODA4Cg=="}
{"id":"message-length","outcome":"limit","limit":"value_size","error":"a longer text","print_b64":"aGk="}
"#;

const CASES: &str = r#"{"id":"equal","src":"print(\"hi\")"}
{"id":"not-ported","src":"later()"}
{"id":"print","src":"print(\"hi\")"}
{"id":"error-text","src":"1 + \"a\""}
{"id":"outcome","src":"x"}
{"id":"truncated","src":"y"}
{"id":"rejected-equal","src":"exec()"}
{"id":"rejected-differs","src":"exec()"}
{"id":"timing-equal","src":"now()"}
{"id":"timing-differs","src":"now()"}
{"id":"order-equal","src":"keys(m)"}
{"id":"order-differs","src":"keys(m)"}
{"id":"intended","src":"a"}
{"id":"intended-no-defect","src":"b"}
{"id":"intended-no-row","src":"c"}
{"id":"intended-equal","src":"d"}
{"id":"intended-wrong","src":"e"}
{"id":"modulo","src":"1 % 0.5"}
{"id":"fault","src":"f"}
{"id":"min-int","src":"g"}
{"id":"message-length","src":"h"}
"#;

const INTENDED: &str = r#"{"id":"intended","outcome":"error","error_class":"type","error":"boom","defects":["row-a"]}
{"id":"intended-no-defect","outcome":"error","error_class":"type","error":"boom"}
{"id":"intended-no-row","outcome":"error","error_class":"type","error":"boom","defects":["row-b"]}
{"id":"intended-equal","outcome":"ok","print_b64":"aGk=","defects":["row-a"]}
{"id":"intended-wrong","outcome":"error","error_class":"type","error":"other","defects":["row-a"]}
{"id":"ghost","outcome":"ok","defects":["row-a"]}
"#;

const GHOST: &str = "{\"id\":\"ghost\",\"outcome\":\"ok\",\"defects\":[\"row-a\"]}\n";

const README: &str = "| defect | what |\n|---|---|\n| `row-a` | the first |\n";

const ONE: &str = "{\"id\":\"equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n";
const SHORT: &str = "{\"id\":\"equal\",\"outcome\":\"ok\"}\n";
const OTHER: &str = "{\"id\":\"other\",\"outcome\":\"ok\"}\n";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    /// What `--out` and `--retry` wrote.
    out: String,
    retry: String,
}

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("parity-compare-run-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

/// Runs `parity compare-run` on `go` and `rust` with the cases, the intended results and the README rows of the
/// fixture, and `flags`.
fn compare(name: &str, go: &str, rust: &str, intended: &str, flags: &[&str]) -> Run {
    let dir = scratch(name);
    let write = |file: &str, text: &str| {
        let path = dir.join(file);
        fs::write(&path, text).expect("a fixture file");
        path
    };
    let (go, rust) = (write("go.jsonl", go), write("rust.jsonl", rust));
    let (cases, intended) = (
        write("cases.jsonl", CASES),
        write("intended.jsonl", intended),
    );
    let readme = write("README.md", README);
    let (out, retry) = (dir.join("out.jsonl"), dir.join("retry.jsonl"));
    let output = Command::new(env!("CARGO_BIN_EXE_parity"))
        .arg("compare-run")
        .args(["--go", go.to_str().unwrap()])
        .args(["--rust", rust.to_str().unwrap()])
        .args(["--cases", cases.to_str().unwrap()])
        .args(["--intended", intended.to_str().unwrap()])
        .args(["--readme", readme.to_str().unwrap()])
        .args(["--out", out.to_str().unwrap()])
        .args(["--retry", retry.to_str().unwrap()])
        .args(flags)
        .output()
        .expect("the parity binary runs");
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(dir.to_str().unwrap(), "DIR");
    let run = Run {
        code: output.status.code(),
        stdout: text(&output.stdout),
        stderr: text(&output.stderr),
        out: fs::read_to_string(&out).unwrap_or_default(),
        retry: fs::read_to_string(&retry).unwrap_or_default(),
    };
    let _ = fs::remove_dir_all(&dir);
    run
}

#[test]
fn counts_each_verdict_and_names_each_difference() {
    let run = compare(
        "verdicts",
        GO,
        RUST,
        INTENDED,
        &["--auto-known", "--shapes", "--show", "50"],
    );
    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stdout,
        "case \"print\" differs in print_b64\n  source:   11 bytes: \"print(\\\"hi\\\")\"\n  go:   {\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGkh\"}\ncase \"error-text\" differs in error\n  source:   7 bytes: \"1 + \\\"a\\\"\"\n  go:   {\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"one\"}\n  rust: {\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"two\"}\ncase \"outcome\" differs in outcome\n  source:   1 bytes: \"x\"\n  go:   {\"id\":\"outcome\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"outcome\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"x\"}\ncase \"truncated\" differs in print_truncated\n  source:   1 bytes: \"y\"\n  go:   {\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\",\"print_truncated\":true}\n  rust: {\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\ncase \"rejected-differs\" differs in check result\n  source:   6 bytes: \"exec()\"\n  go:   {\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"exec\"]}\n  rust: {\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"open\"]}\ncase \"timing-differs\" differs in outcome or limit of a timing case\n  source:   5 bytes: \"now()\"\n  go:   {\"id\":\"timing-differs\",\"outcome\":\"ok\",\"timing\":true}\n  rust: {\"id\":\"timing-differs\",\"outcome\":\"error\",\"error\":\"x\"}\ncase \"order-differs\" differs in order-sensitive case\n  source:   7 bytes: \"keys(m)\"\n  go:   {\"id\":\"order-differs\",\"outcome\":\"ok\",\"order_sensitive\":true,\"print_b64\":\"YQpiCg==\"}\n  rust: {\"id\":\"order-differs\",\"outcome\":\"ok\",\"print_b64\":\"YQpiCmMK\"}\ncase \"intended-no-defect\" differs in intended entry without a defect\n  source:   1 bytes: \"b\"\n  go:   {\"id\":\"intended-no-defect\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"intended-no-defect\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\ncase \"intended-no-row\" differs in defect row-b has no row in the README\n  source:   1 bytes: \"c\"\n  go:   {\"id\":\"intended-no-row\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"intended-no-row\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\ncase \"intended-equal\" differs in intended entry equal to the reference\n  source:   1 bytes: \"d\"\n  go:   {\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\ncase \"intended-wrong\" differs in result is not the intended one\n  source:   1 bytes: \"e\"\n  go:   {\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\nintended entry ghost matches no case of this run\n21 cases: 1 not yet ported, 4 equal, 1 intended differences, 4 known differences, 12 differ\n  intended: 1 x row-a\n  results: error:runtime=2 error:type=1 limit:value_size=1 ok=14 rejected=2\n  known: 1 x faults\n  known: 1 x float-modulo\n  known: 1 x message-length\n  known: 1 x min-int\n  differs: 1 x check result\n  differs: 1 x defect row-b has no row in the README\n  differs: 1 x error\n  differs: 1 x intended entry equal to the reference\n  differs: 1 x intended entry for a case that did not run\n  differs: 1 x intended entry without a defect\n  differs: 1 x order-sensitive case\n  differs: 1 x outcome\n  differs: 1 x outcome or limit of a timing case\n  differs: 1 x print_b64\n  differs: 1 x print_truncated\n  differs: 1 x result is not the intended one\n"
    );
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.out,
        "{\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGkh\"}\n{\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"one\"}\n{\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"two\"}\n{\"id\":\"outcome\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"outcome\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"x\"}\n{\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\",\"print_truncated\":true}\n{\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"exec\"]}\n{\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"open\"]}\n{\"id\":\"timing-differs\",\"outcome\":\"ok\",\"timing\":true}\n{\"id\":\"timing-differs\",\"outcome\":\"error\",\"error\":\"x\"}\n{\"id\":\"order-differs\",\"outcome\":\"ok\",\"order_sensitive\":true,\"print_b64\":\"YQpiCg==\"}\n{\"id\":\"order-differs\",\"outcome\":\"ok\",\"print_b64\":\"YQpiCmMK\"}\n{\"id\":\"intended-no-defect\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-no-defect\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\n{\"id\":\"intended-no-row\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-no-row\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\n{\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n"
    );
    assert_eq!(
        run.retry,
        "{\"id\":\"print\",\"src\":\"print(\\\"hi\\\")\"}\n{\"id\":\"error-text\",\"src\":\"1 + \\\"a\\\"\"}\n{\"id\":\"outcome\",\"src\":\"x\"}\n{\"id\":\"truncated\",\"src\":\"y\"}\n{\"id\":\"rejected-differs\",\"src\":\"exec()\"}\n{\"id\":\"timing-differs\",\"src\":\"now()\"}\n{\"id\":\"order-differs\",\"src\":\"keys(m)\"}\n{\"id\":\"intended-no-defect\",\"src\":\"b\"}\n{\"id\":\"intended-no-row\",\"src\":\"c\"}\n{\"id\":\"intended-equal\",\"src\":\"d\"}\n{\"id\":\"intended-wrong\",\"src\":\"e\"}\n"
    );
}

#[test]
fn without_auto_known_the_known_differences_differ() {
    let run = compare("plain", GO, RUST, INTENDED, &["--show", "2"]);
    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stdout,
        "case \"print\" differs in print_b64\n  source:   11 bytes: \"print(\\\"hi\\\")\"\n  go:   {\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGkh\"}\ncase \"error-text\" differs in error\n  source:   7 bytes: \"1 + \\\"a\\\"\"\n  go:   {\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"one\"}\n  rust: {\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"two\"}\n21 cases: 1 not yet ported, 4 equal, 1 intended differences, 0 known differences, 16 differ\n  intended: 1 x row-a\n  differs: 1 x check result\n  differs: 1 x defect row-b has no row in the README\n  differs: 2 x error\n  differs: 1 x intended entry equal to the reference\n  differs: 1 x intended entry for a case that did not run\n  differs: 1 x intended entry without a defect\n  differs: 1 x order-sensitive case\n  differs: 3 x outcome\n  differs: 1 x outcome or limit of a timing case\n  differs: 2 x print_b64\n  differs: 1 x print_truncated\n  differs: 1 x result is not the intended one\n"
    );
    assert_eq!(run.stderr, "");
    assert_eq!(
        run.out,
        "{\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"print\",\"outcome\":\"ok\",\"print_b64\":\"aGkh\"}\n{\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"one\"}\n{\"id\":\"error-text\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"two\"}\n{\"id\":\"outcome\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"outcome\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"x\"}\n{\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\",\"print_truncated\":true}\n{\"id\":\"truncated\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"exec\"]}\n{\"id\":\"rejected-differs\",\"outcome\":\"rejected\",\"stage\":\"check\",\"forbidden\":[\"open\"]}\n{\"id\":\"timing-differs\",\"outcome\":\"ok\",\"timing\":true}\n{\"id\":\"timing-differs\",\"outcome\":\"error\",\"error\":\"x\"}\n{\"id\":\"order-differs\",\"outcome\":\"ok\",\"order_sensitive\":true,\"print_b64\":\"YQpiCg==\"}\n{\"id\":\"order-differs\",\"outcome\":\"ok\",\"print_b64\":\"YQpiCmMK\"}\n{\"id\":\"intended-no-defect\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-no-defect\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\n{\"id\":\"intended-no-row\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-no-row\",\"outcome\":\"error\",\"error_class\":\"type\",\"error\":\"boom\"}\n{\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"intended-wrong\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"modulo\",\"outcome\":\"error\",\"error_class\":\"runtime\",\"error\":\"integer divide by zero\"}\n{\"id\":\"modulo\",\"outcome\":\"ok\",\"print_b64\":\"MAo=\"}\n{\"id\":\"fault\",\"outcome\":\"error\",\"error_class\":\"runtime\",\"error\":\"slice bounds out of range\"}\n{\"id\":\"fault\",\"outcome\":\"ok\",\"print_b64\":\"MAo=\"}\n{\"id\":\"min-int\",\"outcome\":\"ok\",\"print_b64\":\"eC0K\"}\n{\"id\":\"min-int\",\"outcome\":\"ok\",\"print_b64\":\"eC05MjIzMzcyMDM2ODU0Nzc1ODA4Cg==\"}\n{\"id\":\"message-length\",\"outcome\":\"limit\",\"limit\":\"value_size\",\"error\":\"short\",\"print_b64\":\"aGk=\"}\n{\"id\":\"message-length\",\"outcome\":\"limit\",\"limit\":\"value_size\",\"error\":\"a longer text\",\"print_b64\":\"aGk=\"}\n"
    );
    assert_eq!(
        run.retry,
        "{\"id\":\"print\",\"src\":\"print(\\\"hi\\\")\"}\n{\"id\":\"error-text\",\"src\":\"1 + \\\"a\\\"\"}\n{\"id\":\"outcome\",\"src\":\"x\"}\n{\"id\":\"truncated\",\"src\":\"y\"}\n{\"id\":\"rejected-differs\",\"src\":\"exec()\"}\n{\"id\":\"timing-differs\",\"src\":\"now()\"}\n{\"id\":\"order-differs\",\"src\":\"keys(m)\"}\n{\"id\":\"intended-no-defect\",\"src\":\"b\"}\n{\"id\":\"intended-no-row\",\"src\":\"c\"}\n{\"id\":\"intended-equal\",\"src\":\"d\"}\n{\"id\":\"intended-wrong\",\"src\":\"e\"}\n{\"id\":\"modulo\",\"src\":\"1 % 0.5\"}\n{\"id\":\"fault\",\"src\":\"f\"}\n{\"id\":\"min-int\",\"src\":\"g\"}\n{\"id\":\"message-length\",\"src\":\"h\"}\n"
    );
}

#[test]
fn refuses_a_result_file_that_is_shorter() {
    let run = compare("fewer", GO, SHORT, INTENDED, &[]);
    assert_eq!(run.code, Some(2));
    assert_eq!(
        run.stdout,
        "case \"equal\" differs in print_b64\n  source:   11 bytes: \"print(\\\"hi\\\")\"\n  go:   {\"id\":\"equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n  rust: {\"id\":\"equal\",\"outcome\":\"ok\"}\n"
    );
    assert_eq!(
        run.stderr,
        "parity: the result files have different lengths\n"
    );
    assert_eq!(
        run.out,
        "{\"id\":\"equal\",\"outcome\":\"ok\",\"print_b64\":\"aGk=\"}\n{\"id\":\"equal\",\"outcome\":\"ok\"}\n"
    );
    assert_eq!(
        run.retry,
        "{\"id\":\"equal\",\"src\":\"print(\\\"hi\\\")\"}\n"
    );
}

#[test]
fn refuses_results_of_another_case() {
    let run = compare("ids", SHORT, OTHER, INTENDED, &[]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "parity: line 1: ids \"equal\" and \"other\" differ\n"
    );
    assert_eq!(run.out, "");
    assert_eq!(run.retry, "");
}

#[test]
fn refuses_a_line_that_is_not_json() {
    let run = compare("json", "x\n", ONE, INTENDED, &[]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "parity: go line 1: expected value at line 1 column 1\n"
    );
    assert_eq!(run.out, "");
    assert_eq!(run.retry, "");
}

#[test]
fn passes_a_clean_run() {
    let run = compare("clean", ONE, ONE, "", &["--shapes"]);
    assert_eq!(run.code, Some(0));
    assert_eq!(
        run.stdout,
        "1 cases: 0 not yet ported, 1 equal, 0 intended differences, 0 known differences, 0 differ\n  results: ok=1\n"
    );
    assert_eq!(run.stderr, "");
    assert_eq!(run.out, "");
    assert_eq!(run.retry, "");
}

#[test]
fn fails_an_intended_result_for_a_case_that_did_not_run() {
    let run = compare("ghost", ONE, ONE, GHOST, &[]);
    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stdout,
        "intended entry ghost matches no case of this run\n1 cases: 0 not yet ported, 1 equal, 0 intended differences, 0 known differences, 1 differ\n  differs: 1 x intended entry for a case that did not run\n"
    );
    assert_eq!(run.stderr, "");
    assert_eq!(run.out, "");
    assert_eq!(run.retry, "");
}
