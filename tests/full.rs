//! ort: Open Router CLI
//! https://github.com/grahamking/ort
//!
//! MIT License
//! Copyright (c) 2025 Graham King

use ort_openrouter_cli::cli;

mod shared;

/*
 * TODO: Get the error from the thread
#[test]
fn test_invalid_model_name() {
    let mut out = Cursor::new(vec![]);

    let args = ["ort", "-m", "testxyz", "Hello"]
        .into_iter()
        .map(|s| s.to_string())
        .collect();
    let ret = cli::main(args, true, &mut out);
    match ret {
        Ok(_) => panic!("Invalid model ID should have produced an error"),
        Err(err) => {
            assert!(err.to_string().contains("testxyz is not a valid model ID"));
        }
    }
}
*/

#[test]
fn test_hello() {
    if shared::should_skip_live_tests() {
        return;
    }
    let model = std::env::var("ORT_LIVE_TEST_MODEL")
        .unwrap_or_else(|_| "meta-llama/llama-3.1-8b-instruct".to_string());
    let priority =
        std::env::var("ORT_LIVE_TEST_PRIORITY").unwrap_or_else(|_| "latency".to_string());
    let mut out = Vec::new();

    let args: Vec<String> = [
        "ort",
        "-m",
        model.as_str(),
        "-p",
        priority.as_str(),
        "-r",
        "low",
        "Hello",
    ]
    .into_iter()
    .map(|s| s.to_string())
    .collect();
    let ret = cli::main(&args, shared::env(), false, &mut out);
    assert!(matches!(ret, Ok(0)));

    let contents = String::from_utf8_lossy(&out);
    if contents.is_empty() {
        panic!("No output from 'ort'. Try it at the command line.");
    }
    let mut lines = contents.lines();

    let first_line = lines.next().unwrap();
    assert!(
        shared::HELLO.iter().any(|hello| first_line.contains(hello)),
        "Response does not contain greeting: '{first_line}'"
    );

    let last_line = lines.last().unwrap();
    assert!(
        last_line.starts_with("Stats: "),
        "Invalid last line: '{last_line}'",
    );
}

#[test]
fn test_list() {
    if shared::should_skip_live_tests() {
        return;
    }
    let mut out = Vec::new();

    let args: Vec<String> = ["ort", "list"].into_iter().map(|s| s.to_string()).collect();
    match cli::main(&args, shared::env(), false, &mut out) {
        // success
        Ok(0) => {}
        Ok(x) => {
            panic!("cli::main exit code: {x}");
        }
        Err(err) => {
            panic!("cli::main err: {}", err.as_string());
        }
    }

    let contents = String::from_utf8_lossy(&out);
    let mut count = 0;
    for line in contents.lines() {
        count += 1;
        if line == "openrouter/auto" {
            return;
        }
    }
    // List is ordered alphabetically, should have many before
    assert!(count > 20, "Too few lines: {count}");
    panic!("List did not include openrouter/auto");
}
