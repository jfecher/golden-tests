use goldentests::{TestConfig, TestResult};
use std::{fs, path::Path, process::Command, time::SystemTime};

#[test]
fn run_goldentests_example() -> TestResult<()> {
    let config = TestConfig::new("python", "examples", "# ");
    config.run_tests()
}

const WARNING_FIXTURE_MARKER: &str = ".goldentests-warning-fixtures";

#[test]
#[ignore = "subprocess helper for the library warning test"]
fn run_warning_fixtures() {
    // A direct --include-ignored run must not execute an unrelated cases directory.
    if Path::new(WARNING_FIXTURE_MARKER).is_file() {
        TestConfig::new("python", "cases", "#").run_tests().unwrap();
    }
}

#[test]
fn library_warns_once_per_file_without_test_commands() {
    // Capture the library's stderr in a separate process without requiring the CLI.
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.args(["--ignored", "--exact", "run_warning_fixtures", "--nocapture"]);
    check_warnings("library", child);
}

#[cfg(feature = "binary")]
#[test]
fn cli_warns_once_per_file_without_test_commands() {
    check_warnings("cli", Command::new(env!("CARGO_BIN_EXE_goldentests")));
}

struct FixtureCleanup<'a>(&'a Path);

impl Drop for FixtureCleanup<'_> {
    fn drop(&mut self) {
        let result = fs::remove_dir_all(self.0);
        // Report cleanup errors unless a fixture failure is already unwinding.
        if !std::thread::panicking() {
            result.unwrap();
        }
    }
}

fn check_warnings(kind: &str, mut command: Command) {
    let timestamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{}-{}-{}", kind, std::process::id(), timestamp));
    fs::create_dir(&dir).unwrap();
    let cleanup = FixtureCleanup(&dir);
    fs::write(dir.join(WARNING_FIXTURE_MARKER), "").unwrap();
    // Use a local configuration so the CLI doesn't pick up a parent project's goldentests.toml.
    fs::write(
        dir.join("goldentests.toml"),
        "binary_path = 'python'\ntest_path = 'cases'\ntest_line_prefix = '#'\n",
    )
    .unwrap();
    let cases = dir.join("cases");
    fs::create_dir(&cases).unwrap();
    for (name, contents) in [
        ("empty.py", ""),
        ("spacing.py", "# args: foo\n# expected stdout:"),
        ("comment.py", "#comment"),
        ("args.py", "#args:"),
        ("after.py", "#args after:"),
        ("stdout.py", "#expected stdout:"),
        ("stderr.py", "#expected stderr:"),
        ("status.py", "#expected exit status: 0"),
        (
            "multiline.py",
            "import sys\nprint('one\\ntwo')\nprint('three\\nfour', file=sys.stderr)\n\
             #expected stdout:\n#one\n#two\n\n#expected stderr:\n#three\n#four\n",
        ),
    ] {
        fs::write(cases.join(name), contents).unwrap();
    }

    let output = command.current_dir(&dir).output().unwrap();
    drop(cleanup);

    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{}", stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("ran 9 ") && stdout.contains("9 passing"), "{}", stdout);
    assert_eq!(stderr.lines().count(), 3, "{}", stderr);
    for name in ["empty.py", "spacing.py", "comment.py"] {
        assert!(
            stderr.lines().any(|line| {
                line.contains("warning: no test commands")
                    && line.contains(name)
                    && line.contains("prefix \"#\"")
                    && line.contains("spaces")
            }),
            "{}",
            stderr
        );
    }
}
