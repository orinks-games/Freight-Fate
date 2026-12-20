"use strict";
// The TestFlight "What to Test" note, for ios-testflight.yml.
//
//   node what-to-test.cjs check   fail when a Friends upload has no usable note
//   node what-to-test.cjs write   check, then write WHATS_NEW to $GITHUB_ENV
//
// Inputs come from the environment: WHATS_NEW_INPUT (the whats_new input),
// UPLOAD, TESTERS, GITHUB_EVENT_NAME, GITHUB_REF_NAME, GITHUB_SHA and
// COMMIT_SUBJECT.
//
// A Friends upload (a dispatch with upload=true and testers=friends) goes to
// outside testers, who read the note in the TestFlight app. It must have a
// hand-written note that says what to try in this build: no commit hashes,
// pull request numbers, branch boilerplate, keyboard keys or British
// spellings. Every other run (each push build, a testers=internal upload, a
// verification run) keeps the one-line branch-and-commit note when whats_new
// is empty.
const { appendFileSync } = require("node:fs");
const { randomUUID } = require("node:crypto");

// App Store Connect's limit for a build's What to Test text.
const MAX_LENGTH = 4000;

const KEYBOARD = [
  /\b(?:ctrl|control key|alt key|alt\+|shift key|shift\+|cmd|command key|option key)\b/i,
  /\b(?:escape|esc|backspace|spacebar|space bar)\b/i,
  /\b(?:enter|return|tab|space|delete|home|end|insert) key\b/i,
  /\bpress(?:ing)? (?:enter|return|tab|space|escape)\b/i,
  /\b(?:up|down|left|right) arrow\b/i,
  /\barrow keys?\b/i,
  /\bpage (?:up|down)\b/i,
  /\bF(?:[1-9]|1[0-2])\b/,
  /\b(?:keyboard|hotkey|keystroke)s?\b/i,
  // "press T", "press 4": a single key name.
  /\b[Pp]ress(?:ing)? [A-Z0-9]\b/,
];

// British spelling, with the American word to use.
const BRITISH = [
  [/\bcolour(?:s|ed|ing|ful)?\b/i, "color"],
  [/\bfavourite(?:s)?\b/i, "favorite"],
  [/\bbehaviour(?:s)?\b/i, "behavior"],
  [/\bhonour(?:s|ed)?\b/i, "honor"],
  [/\bneighbour(?:s|ing|hood)?\b/i, "neighbor"],
  [/\bharbour(?:s)?\b/i, "harbor"],
  [/\blabour\b/i, "labor"],
  [/\bcentre(?:s|d)?\b/i, "center"],
  [/\b(?:kilo)?metre(?:s)?\b/i, "meter / kilometer"],
  [/\blitre(?:s)?\b/i, "liter"],
  [/\btheatre(?:s)?\b/i, "theater"],
  [/\btravell(?:ed|ing|er|ers)\b/i, "traveled / traveling"],
  [/\bcancell(?:ed|ing)\b/i, "canceled / canceling"],
  [/\blabell(?:ed|ing)\b/i, "labeled / labeling"],
  [/\bsignall(?:ed|ing)\b/i, "signaled / signaling"],
  [/\btyres?\b/i, "tire"],
  [/\bkerbs?\b/i, "curb"],
  [/\blorr(?:y|ies)\b/i, "truck"],
  [/\b(?:organ|real|recogn|custom|priorit|apolog|optim|minim|maxim|summar)is(?:e|es|ed|ing|ation)\b/i, "-ize spelling"],
  [/\blicence(?:s)?\b/i, "license"],
  [/\bdefence\b/i, "defense"],
  [/\bcatalogue(?:s)?\b/i, "catalog"],
  [/\baluminium\b/i, "aluminum"],
];

// Problems with a note meant for Friends testers; an empty list means it is fine.
function friendsNoteProblems(note) {
  const text = typeof note === "string" ? note.trim() : "";
  if (!text) {
    return ["Friends builds need a What to Test note. Dispatch again with -f whats_new=\"...\": what to try in this build, in plain words."];
  }
  const problems = [];
  const found = (re) => {
    const m = text.match(re);
    return m ? m[0] : null;
  };
  if (text.length > MAX_LENGTH) {
    problems.push(`The note is ${text.length} characters; TestFlight takes at most ${MAX_LENGTH}.`);
  }
  let hit;
  if ((hit = found(/\b(?=[0-9a-f]*[0-9])(?=[0-9a-f]*[a-f])[0-9a-f]{7,40}\b/i))) {
    problems.push(`Drop the commit hash "${hit}".`);
  }
  if ((hit = found(/#\d+|\bPR\s*#?\d+|\bpull requests?\b|\bgithub\b/i))) {
    problems.push(`Drop the pull request or GitHub reference "${hit}".`);
  }
  if ((hit = found(/\bbuilt from\b|\[skip [^\]]*\]|\bco-authored-by\b|\bsigned-off-by\b|\bcommits?\b|\bchangelog\b|\brefs\/|\borigin\//i))) {
    problems.push(`Drop the build boilerplate "${hit}": say what to try instead.`);
  }
  if ((hit = found(/^(?:feat|fix|ci|chore|docs|refactor|test|perf|build|style)(?:\([^)]*\))?!?:/im))) {
    problems.push(`"${hit}" is a commit prefix; write for testers instead.`);
  }
  for (const re of KEYBOARD) {
    if ((hit = found(re))) {
      problems.push(`"${hit}" is a keyboard key; Friends play on iPhone, so name the touch action or on-screen button.`);
      break;
    }
  }
  for (const [re, american] of BRITISH) {
    if ((hit = found(re))) problems.push(`Use American spelling: "${hit}" (${american}).`);
  }
  return problems;
}

function isFriendsUpload(env) {
  return env.GITHUB_EVENT_NAME !== "push" && env.UPLOAD === "true" && env.TESTERS === "friends";
}

// The note for this run, or throws with the problems for a Friends upload.
function whatToTest(env) {
  const input = (env.WHATS_NEW_INPUT || "").trim();
  // A Friends note is checked whenever there is one, so a verification run
  // can try the wording before the real upload.
  const friends = env.GITHUB_EVENT_NAME !== "push" && env.TESTERS === "friends";
  if (isFriendsUpload(env) || (friends && input)) {
    const problems = friendsNoteProblems(input);
    if (problems.length) {
      const err = new Error(problems.join("\n"));
      err.problems = problems;
      throw err;
    }
    return input;
  }
  if (input) return input;
  const sha = (env.GITHUB_SHA || "").slice(0, 12);
  return `Built from ${env.GITHUB_REF_NAME} at ${sha}: ${env.COMMIT_SUBJECT || ""}`.trimEnd();
}

module.exports = { friendsNoteProblems, isFriendsUpload, whatToTest, MAX_LENGTH };

if (require.main === module) {
  const mode = process.argv[2];
  if (mode !== "check" && mode !== "write") {
    console.error("Usage: what-to-test.cjs check|write");
    process.exit(2);
  }
  let note;
  try {
    note = whatToTest(process.env);
  } catch (err) {
    for (const problem of err.problems || [err.message]) console.log(`::error::${problem}`);
    process.exit(1);
  }
  if (mode === "check") {
    console.log(isFriendsUpload(process.env) ? "The Friends note is ready." : "No Friends upload, so no note is required.");
  } else {
    if (!process.env.GITHUB_ENV) {
      console.error("GITHUB_ENV is missing.");
      process.exit(1);
    }
    const delimiter = `EOF_${randomUUID()}`;
    appendFileSync(process.env.GITHUB_ENV, `WHATS_NEW<<${delimiter}\n${note}\n${delimiter}\n`);
    console.log(`What to Test:\n${note}`);
  }
}
