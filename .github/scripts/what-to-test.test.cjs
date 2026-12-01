"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { mkdtempSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { tmpdir } = require("node:os");
const { join } = require("node:path");
const { spawnSync } = require("node:child_process");
const { friendsNoteProblems: problems, whatToTest, MAX_LENGTH } = require("./what-to-test.cjs");

const GOOD = 'Start a new career and, at the terminal, open First-day briefing. \u2022 It should tell you: "Choose Back or use a two-finger scrub to leave."';
const base = { GITHUB_REF_NAME: "dev", GITHUB_SHA: "0123456789abcdef0123456789abcdef01234567", COMMIT_SUBJECT: "Fix the dock" };
const push = { ...base, GITHUB_EVENT_NAME: "push", UPLOAD: "true", TESTERS: "internal" };
const friends = { ...base, GITHUB_EVENT_NAME: "workflow_dispatch", UPLOAD: "true", TESTERS: "friends" };
const internal = { ...friends, TESTERS: "internal" };
const verify = { ...friends, UPLOAD: "false" };

test("a plain tester note passes", () => {
  assert.deepEqual(problems(GOOD), []);
  assert.deepEqual(problems("Drive to Seattle and merge onto I-5. Tap Home to end the day."), []);
});
test("an empty Friends note fails and says how to fix it", () => {
  for (const note of ["", "   \n ", undefined]) {
    const p = problems(note);
    assert.equal(p.length, 1);
    assert.match(p[0], /whats_new/);
  }
});
test("commit hashes, PR numbers and boilerplate fail", () => {
  for (const note of [
    "Fixed in 2c511597.",
    "See #556 for the docks.",
    "From PR 556: new docks.",
    "Merged pull request for the docks.",
    "Details on GitHub.",
    "Built from dev at 0123456789ab: Fix the dock",
    "New docks [skip ios]",
    "fix(ios): new docks",
    "Every commit since 134.",
    "See the changelog.",
  ]) assert.notDeepEqual(problems(note), [], note);
});
test("keyboard keys fail", () => {
  for (const note of [
    "Press Enter at the terminal.", "Hit Escape to leave.", "Use the arrow keys.",
    "Press F1 for help.", "Ctrl+S saves.", "Press T for the time.", "Tap the space bar.",
    "Use the keyboard to steer.", "Press the Tab key.",
  ]) assert.notDeepEqual(problems(note), [], note);
});
test("British spellings fail with the American word", () => {
  for (const [note, american] of [
    ["Pick a colour for the cab.", /color/], ["Your favourite dock.", /favorite/],
    ["Drive to the town centre.", /center/], ["Fuel is now per litre.", /liter/],
    ["Distance travelled shows.", /traveled/], ["Check your tyres.", /tire/],
    ["Customise the cab.", /-ize/], ["The truck's behaviour changed.", /behavior/],
  ]) {
    const p = problems(note);
    assert.equal(p.length, 1, note);
    assert.match(p[0], american);
  }
});
test("an overlong note fails", () => {
  assert.notDeepEqual(problems("Drive. ".repeat(MAX_LENGTH)), []);
});
test("a Friends upload needs a clean note and uses it as written", () => {
  assert.throws(() => whatToTest(friends), /whats_new/);
  assert.throws(() => whatToTest({ ...friends, WHATS_NEW_INPUT: "Fixed in 2c511597." }), /commit hash/);
  assert.equal(whatToTest({ ...friends, WHATS_NEW_INPUT: `  ${GOOD}\n` }), GOOD);
});
test("push and internal builds keep the one-line note", () => {
  const line = "Built from dev at 0123456789ab: Fix the dock";
  assert.equal(whatToTest(push), line);
  assert.equal(whatToTest({ ...push, TESTERS: "friends" }), line);
  assert.equal(whatToTest(internal), line);
  assert.equal(whatToTest(verify), line);
  assert.equal(whatToTest({ ...internal, WHATS_NEW_INPUT: "PR 556 docks" }), "PR 556 docks");
});
test("a verification run checks a Friends note when one is given", () => {
  assert.throws(() => whatToTest({ ...verify, WHATS_NEW_INPUT: "Press Enter." }), /keyboard/);
  assert.equal(whatToTest({ ...verify, WHATS_NEW_INPUT: GOOD }), GOOD);
});
test("the command line fails a bad Friends upload and writes a good note", () => {
  const dir = mkdtempSync(join(tmpdir(), "what-to-test-"));
  try {
    const envFile = join(dir, "env");
    writeFileSync(envFile, "");
    const run = (mode, extra) => spawnSync(process.execPath, [join(__dirname, "what-to-test.cjs"), mode], {
      encoding: "utf8", env: { PATH: process.env.PATH, GITHUB_ENV: envFile, ...friends, ...extra },
    });
    const bad = run("check", { WHATS_NEW_INPUT: "" });
    assert.equal(bad.status, 1);
    assert.match(bad.stdout, /::error::Friends builds need a What to Test note/);
    assert.equal(run("check", { WHATS_NEW_INPUT: GOOD }).status, 0);
    assert.equal(run("write", { WHATS_NEW_INPUT: GOOD }).status, 0);
    assert.match(readFileSync(envFile, "utf8"), /^WHATS_NEW<<(EOF_[0-9a-f-]+)\n.*Choose Back.*\n\1\n$/);
    assert.equal(run("nope", {}).status, 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
