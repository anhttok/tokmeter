//! Transcript reading, told as stories: each test builds a small transcript and checks the
//! token totals a person would count by hand.

use jiff::Timestamp;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use tokmeter::tokens::{ByModel, Channels, grand_total};
use tokmeter::transcripts::reader::{ReadState, read_incremental, read_since};

// ---- helpers: build transcript lines and files -------------------------------------------

#[allow(clippy::too_many_arguments)] // a test fixture: one argument per transcript field
fn assistant_line(msg_id: &str, req: &str, model: &str, ts: &str, input: u64, output: u64, cache_read: u64, w5m: u64, w1h: u64) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{ts}","requestId":"{req}","sessionId":"s1","message":{{"id":"{msg_id}","model":"{model}","content":[{{"type":"text","text":"hi"}}],"usage":{{"input_tokens":{input},"output_tokens":{output},"cache_read_input_tokens":{cache_read},"cache_creation_input_tokens":{},"cache_creation":{{"ephemeral_5m_input_tokens":{w5m},"ephemeral_1h_input_tokens":{w1h}}}}}}}}}"#,
        w5m + w1h
    )
}

struct Workspace {
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tokmeter-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Workspace { dir }
    }
    fn write(&self, file: &str, lines: &[String]) -> PathBuf {
        let p = self.dir.join(file);
        fs::write(&p, lines.join("\n") + "\n").unwrap();
        p
    }
    fn append(&self, p: &PathBuf, text: &str) {
        fs::OpenOptions::new().append(true).open(p).unwrap().write_all(text.as_bytes()).unwrap();
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn count_everything(files: &[PathBuf]) -> ByModel {
    read_since(files, "2000-01-01T00:00:00Z".parse::<Timestamp>().unwrap())
}

fn assert_totals(by_model: &ByModel, model: &str, messages: u64, ch: Channels) {
    let t = by_model.get(model).unwrap_or_else(|| panic!("no totals for {model}: {by_model:?}"));
    assert_eq!(t.messages, messages, "message count for {model}");
    assert_eq!(t.channels, ch, "channels for {model}");
}

const T: &str = "2026-12-07T05:00:00.000Z";
const OPUS: &str = "claude-opus-5-5";

// ---- stories ----------------------------------------------------------------------------

#[test]
fn a_message_repeated_on_every_content_block_is_counted_once() {
    let ws = Workspace::new("dup");
    let line = assistant_line("msg_1", "req_1", OPUS, T, 2, 100, 5000, 300, 0);
    let f = ws.write("a.jsonl", &[line.clone(), line.clone(), line]);
    assert_totals(
        &count_everything(&[f]),
        OPUS,
        1,
        Channels { input: 2, output: 100, cache_read: 5000, cache_write_5m: 300, cache_write_1h: 0 },
    );
}

#[test]
fn a_partial_copy_never_lowers_the_final_usage() {
    let ws = Workspace::new("partial");
    let partial = assistant_line("msg_1", "req_1", OPUS, T, 2, 1, 5000, 0, 900);
    let final_ = assistant_line("msg_1", "req_1", OPUS, T, 2, 640, 5000, 0, 900);
    // Claude Code writes the partial copy first; either order must give the final usage.
    let partial_first = ws.write("a.jsonl", &[partial.clone(), final_.clone()]);
    let final_first = ws.write("b.jsonl", &[final_, partial]);
    assert_eq!(count_everything(&[partial_first])[OPUS].channels.output, 640);
    assert_eq!(count_everything(&[final_first])[OPUS].channels.output, 640);
}

#[test]
fn the_same_message_in_a_subagent_replay_file_is_not_counted_twice() {
    let ws = Workspace::new("replay");
    let parent = ws.write("parent.jsonl", &[assistant_line("msg_1", "req_1", OPUS, T, 1, 50, 10, 0, 0)]);
    let replay = ws.write("replay.jsonl", &[assistant_line("msg_1", "req_9", OPUS, T, 1, 50, 10, 0, 0)]);
    assert_eq!(count_everything(&[parent, replay])[OPUS].messages, 1);
}

#[test]
fn synthetic_messages_and_api_error_lines_are_ignored() {
    let ws = Workspace::new("skip");
    let synthetic = assistant_line("msg_s", "req_s", "<synthetic>", T, 0, 10, 0, 0, 0);
    let error = assistant_line("msg_e", "req_e", OPUS, T, 5, 5, 0, 0, 0).replacen(
        r#""type":"assistant""#,
        r#""type":"assistant","isApiErrorMessage":true"#,
        1,
    );
    let user = r#"{"type":"user","timestamp":"2026-12-07T05:00:00Z","message":{"role":"user","content":"usage"}}"#.to_string();
    let f = ws.write("a.jsonl", &[synthetic, error, user, "not json at all \"usage\" \"assistant\"".into()]);
    assert!(count_everything(&[f]).is_empty());
}

#[test]
fn an_advisor_iteration_is_counted_under_its_own_model() {
    let ws = Workspace::new("advisor");
    let line = assistant_line("msg_1", "req_1", OPUS, T, 1, 10, 0, 0, 0).replacen(
        r#""input_tokens":1"#,
        r#""iterations":[{"type":"message","input_tokens":1},{"type":"advisor_message","model":"claude-haiku-5-5","input_tokens":7,"output_tokens":3}],"input_tokens":1"#,
        1,
    );
    let by_model = count_everything(&[ws.write("a.jsonl", &[line])]);
    assert_eq!(by_model[OPUS].channels.output, 10);
    assert_totals(&by_model, "claude-haiku-5-5", 1, Channels { input: 7, output: 3, ..Default::default() });
}

#[test]
fn cache_writes_without_a_ttl_split_count_as_five_minute_writes() {
    let ws = Workspace::new("nosplit");
    let line = format!(
        r#"{{"type":"assistant","timestamp":"{T}","requestId":"r","message":{{"id":"m","model":"{OPUS}","usage":{{"input_tokens":1,"output_tokens":1,"cache_creation_input_tokens":400}}}}}}"#
    );
    assert_eq!(count_everything(&[ws.write("a.jsonl", &[line])])[OPUS].channels.cache_write_5m, 400);
}

#[test]
fn messages_before_the_window_are_left_out() {
    let ws = Workspace::new("window");
    let old = assistant_line("msg_old", "r1", OPUS, "2026-12-01T00:00:00Z", 1, 999, 0, 0, 0);
    let new = assistant_line("msg_new", "r2", OPUS, T, 1, 5, 0, 0, 0);
    let f = ws.write("a.jsonl", &[old, new]);
    let by_model = read_since(&[f], "2026-12-07T00:00:00Z".parse().unwrap());
    assert_eq!(by_model[OPUS].channels.output, 5);
}

/// Unix seconds `mins` minutes after T (sample times in the incremental stories).
fn at(mins: i64) -> i64 {
    T.parse::<Timestamp>().unwrap().as_second() + mins * 60
}

/// Transcript timestamp `mins` minutes after T.
fn ts(mins: i64) -> String {
    Timestamp::from_second(at(mins)).unwrap().to_string()
}

#[test]
fn the_first_sample_counts_nothing_and_later_samples_count_only_new_lines() {
    let ws = Workspace::new("incr");
    let f = ws.write("a.jsonl", &[assistant_line("msg_1", "r1", OPUS, &ts(0), 1, 100, 0, 0, 0)]);
    let mut state = ReadState::default();
    assert!(read_incremental(std::slice::from_ref(&f), &mut state, at(1)).is_empty(), "first run only sets offsets");

    ws.append(&f, &(assistant_line("msg_2", "r2", OPUS, &ts(3), 1, 20, 0, 0, 0) + "\n"));
    let second = read_incremental(std::slice::from_ref(&f), &mut state, at(6));
    assert_totals(&second, OPUS, 1, Channels { input: 1, output: 20, ..Default::default() });

    assert!(read_incremental(&[f], &mut state, at(11)).is_empty(), "nothing new, nothing counted");
}

#[test]
fn a_half_written_last_line_waits_for_the_next_sample() {
    let ws = Workspace::new("half");
    let f = ws.write("a.jsonl", &[assistant_line("msg_0", "r0", OPUS, &ts(0), 0, 1, 0, 0, 0)]);
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&f), &mut state, at(1));

    let line = assistant_line("msg_1", "r1", OPUS, &ts(2), 1, 30, 0, 0, 0);
    let (head, tail) = line.split_at(line.len() / 2);
    ws.append(&f, head);
    assert!(read_incremental(std::slice::from_ref(&f), &mut state, at(6)).is_empty(), "incomplete line not read yet");
    ws.append(&f, &format!("{tail}\n"));
    assert_eq!(read_incremental(&[f], &mut state, at(11))[OPUS].channels.output, 30);
}

#[test]
fn a_message_split_across_two_samples_is_counted_once() {
    let ws = Workspace::new("straddle");
    let f = ws.write("a.jsonl", &[assistant_line("msg_0", "r0", OPUS, &ts(0), 0, 1, 0, 0, 0)]);
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&f), &mut state, at(1));

    let line = assistant_line("msg_1", "r1", OPUS, &ts(4), 1, 30, 0, 0, 0);
    ws.append(&f, &(line.clone() + "\n"));
    read_incremental(std::slice::from_ref(&f), &mut state, at(5));
    ws.append(&f, &(line + "\n")); // the next content block of the same message
    assert!(read_incremental(&[f], &mut state, at(10)).is_empty());
}

#[test]
fn a_partial_copy_read_in_one_sample_and_the_final_in_the_next_adds_up_to_the_final() {
    let ws = Workspace::new("partial-runs");
    let f = ws.write("a.jsonl", &[assistant_line("msg_0", "r0", OPUS, &ts(0), 0, 1, 0, 0, 0)]);
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&f), &mut state, at(1));

    ws.append(&f, &(assistant_line("msg_1", "r1", OPUS, &ts(4), 5, 1, 0, 0, 0) + "\n"));
    let first = read_incremental(std::slice::from_ref(&f), &mut state, at(5));
    ws.append(&f, &(assistant_line("msg_1", "r1", OPUS, &ts(6), 5, 640, 0, 0, 0) + "\n"));
    let second = read_incremental(&[f], &mut state, at(10));

    assert_eq!(first[OPUS].channels.output + second[OPUS].channels.output, 640);
    assert_eq!(first[OPUS].messages + second[OPUS].messages, 1, "still one message");
}

#[test]
fn a_session_file_that_appears_later_is_counted_but_its_old_history_is_not() {
    let ws = Workspace::new("newfile");
    let a = ws.write("a.jsonl", &[assistant_line("msg_0", "r0", OPUS, &ts(0), 0, 1, 0, 0, 0)]);
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&a), &mut state, at(60));

    // A new root / remounted disk brings a file with yesterday's lines plus one fresh line.
    let b = ws.write(
        "b.jsonl",
        &[
            assistant_line("msg_old", "r_old", OPUS, &ts(-24 * 60), 1, 9999, 0, 0, 0),
            assistant_line("msg_new", "r_new", OPUS, &ts(63), 1, 7, 0, 0, 0),
        ],
    );
    let got = read_incremental(&[a, b], &mut state, at(65));
    assert_totals(&got, OPUS, 1, Channels { input: 1, output: 7, ..Default::default() });
}

#[test]
fn a_rewritten_file_does_not_bring_back_its_history() {
    let ws = Workspace::new("rewrite");
    let f = ws.write(
        "a.jsonl",
        &[assistant_line("msg_1", "r1", OPUS, &ts(0), 1, 50, 0, 0, 0), assistant_line("msg_2", "r2", OPUS, &ts(1), 1, 60, 0, 0, 0)],
    );
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&f), &mut state, at(120));
    // Replaced by a shorter file with one old line and one new line.
    let _ = std::fs::remove_file(&f);
    let f = ws.write(
        "a.jsonl",
        &[assistant_line("msg_1", "r1", OPUS, &ts(0), 1, 50, 0, 0, 0), assistant_line("msg_3", "r3", OPUS, &ts(122), 1, 3, 0, 0, 0)],
    );
    assert_eq!(read_incremental(&[f], &mut state, at(125))[OPUS].channels.output, 3);
}

#[test]
fn a_first_run_with_no_transcripts_still_starts_counting_afterwards() {
    let ws = Workspace::new("empty-first");
    let mut state = ReadState::default();
    assert!(read_incremental(&[], &mut state, at(0)).is_empty());
    let f = ws.write("a.jsonl", &[assistant_line("msg_1", "r1", OPUS, &ts(2), 1, 11, 0, 0, 0)]);
    assert_eq!(read_incremental(&[f], &mut state, at(5))[OPUS].channels.output, 11);
}

#[test]
fn after_a_long_sleep_a_message_split_across_samples_is_still_counted_once() {
    let ws = Workspace::new("sleep");
    let f = ws.write("a.jsonl", &[assistant_line("msg_0", "r0", OPUS, &ts(0), 0, 1, 0, 0, 0)]);
    let mut state = ReadState::default();
    read_incremental(std::slice::from_ref(&f), &mut state, at(1));
    let line = assistant_line("msg_1", "r1", OPUS, &ts(2), 1, 30, 0, 0, 0);
    ws.append(&f, &(line.clone() + "\n"));
    read_incremental(std::slice::from_ref(&f), &mut state, at(3));
    ws.append(&f, &(line + "\n"));
    // Laptop asleep for 3 hours before the next sample.
    assert!(read_incremental(&[f], &mut state, at(3 + 180)).is_empty());
}

#[test]
fn a_full_scan_keeps_a_last_line_without_newline() {
    let ws = Workspace::new("tail");
    let p = ws.dir.join("a.jsonl");
    std::fs::write(&p, assistant_line("msg_1", "r1", OPUS, T, 1, 42, 0, 0, 0)).unwrap();
    assert_eq!(count_everything(&[p])[OPUS].channels.output, 42);
}

#[test]
fn totals_add_up_across_models() {
    let ws = Workspace::new("total");
    let f = ws.write(
        "a.jsonl",
        &[assistant_line("m1", "r1", OPUS, T, 1, 10, 100, 0, 0), assistant_line("m2", "r2", "claude-sonnet-5-5", T, 2, 20, 200, 0, 0)],
    );
    let total = grand_total(&count_everything(&[f]));
    assert_eq!((total.messages, total.channels.output, total.channels.cache_read), (2, 30, 300));
}
