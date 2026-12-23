#!/usr/bin/env python3
"""PreToolUse, Bash, Claude Code only: refuse what `permissions.ask` would stop on, before it does.

Claude Code opens a prompt for every match of an ask rule, in auto mode too. With nobody at the
terminal the agent hangs (290 minutes on 2026-12-23, 206 on 2026-12-22). This hook runs before the
prompt, and its refusal goes back to the agent at once with the form that needs no prompt.

It is a convenience, not a security boundary. The ask rules stay the guard: this hook only ever adds
a refusal, and a command it cannot read, or any error of its own, passes in silence to the prompt
behind it. The rules are read from the settings files on each call; only the advice lives here.

One way through, when a person should decide: line 1 is `# Ask the steward: <reason>` (12 characters
or more). A git command also needs brit-first's line, which must then be line 1, with this one as
line 2. ASK_LIST_PUSHBACK=off turns the hook off.

Splitting into commands and unwrapping env, timeout and the like is capability-tier-gate.py's reader,
shared as brit-first.py shares it. `_read` runs ahead of it because neither reader tells a comment,
a here-document body or a quoted operator from a command, and a false refusal costs work here. It
reads quotes, comments, here-documents and substitutions only. A here-document body and a commit
message are data. A script file, a computed word and a shell fed by a here-document are not looked into.

RETIRE_WHEN: Claude Code can answer an unattended ask rule with a refusal by itself.
"""
import importlib.util
import json
import os
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
MAX_DEPTH = 4
MAX_PATTERN = 60
ASK_LINE = "# Ask the steward: "
BRIT_LINE = "# Brit fallback: "
MIN_REASON = 12
SUBSTITUTED = "__SUBSTITUTED__"
# Quoted characters the shared reader would take for shell syntax, carried through it as private-use ones.
SYNTAX = ";&|(){}<>\n"
HIDE = {ord(c): 0xE000 + i for i, c in enumerate(SYNTAX)}
SHOW = {v: k for k, v in HIDE.items()}
HEREDOC = re.compile(r"<<(-?)[ \t]*(?:'([^'\n]+)'|\"([^\"\n]+)\"|\\?([^\s;&|()<>'\"\\]+))")
MESSAGE_VERBS = {"commit", "tag", "notes", "merge", "stash"}

LEAVE = "Do not do this unattended, in this or another form: leave it and note it for the steward."
MOVE = ("Do not move a branch: take a new name, 'git branch <name>-<short id> <id>', or no branch, "
        "'git checkout --detach <id>'.")
DISCARD = "This discards uncommitted work. Commit it first, or leave it and note it for the steward."
ADVICE = {
    "branch": MOVE,
    "switch": MOVE,
    "checkout": DISCARD,
    "restore": DISCARD,
    "rebase": "Start a new branch from the base, 'git switch -c <new name> <base>', then "
              "'git cherry-pick <old base>..<old branch>'.",
    "reset": "Keep this branch as it is: 'git switch --detach <id>' or 'git switch -c <new name> <id>'.",
    "update-ref": "Make a new ref: 'git branch <new name> <id>'.",
    "symbolic-ref": "To change branch: 'git switch <branch>'.",
    "submodule": "Run the command in each submodule by itself: 'git -C <submodule path> <command>'.",
    "worktree": "Use the plain 'git worktree remove <path>'. If it refuses, the tree is dirty: leave it for the steward.",
    **dict.fromkeys(("clean", "push", "filter-branch", "reflog", "gc", "stash", "rm"), LEAVE),
}
GENERAL = "Go on without this step and note it for the steward."


class Unreadable(Exception):
    """The command's quoting could not be followed; it passes to the prompt."""


def _reader():
    spec = importlib.util.spec_from_file_location("command_parser", ROOT / ".claude/hooks/capability-tier-gate.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _double_quoted(text, i, inner):
    """(content, index after the closing quote) of a double-quoted string whose content starts at i."""
    out = []
    while i < len(text):
        ch = text[i]
        if ch == '"':
            return "".join(out), i + 1
        if ch == "\\":
            out.append(text[i:i + 2].translate(HIDE))
            i += 2
        elif text.startswith("$(", i) or ch == "`":
            i = _substitution(text, i, inner)
            out.append(SUBSTITUTED)
        else:
            out.append(ch.translate(HIDE))
            i += 1
    raise Unreadable("double quote")


def _substitution(text, i, inner):
    """Read the substitution that opens at i into `inner`; the index after it."""
    closer, start = ("`", i + 1) if text[i] == "`" else (")", i + 2)
    body, end = _read(text, start, closer, inner)
    inner.append(body)
    return end


def _read(text, i, closer, inner):
    """(text with only its commands left, index after `closer`), substitutions moved to `inner`."""
    out, bodies, depth = [], [], 0
    while i < len(text):
        ch = text[i]
        if ch == closer and not depth:
            return "".join(out), i + 1
        if ch == "\\":
            out.append(text[i:i + 2])
            i += 2
        elif ch == "'" or text.startswith("$'", i):
            found = re.compile(r"'([^']*)'" if ch == "'" else r"\$'((?:[^'\\]|\\.)*)'", re.S).match(text, i)
            if not found:
                raise Unreadable("single quote")
            out.append("'" + found[1].replace("\\'", " ").translate(HIDE) + "'")
            i = found.end()
        elif ch == '"':
            body, i = _double_quoted(text, i + 1, inner)
            out.append('"' + body + '"')
        elif ch == "`" or text.startswith(("$(", "<(", ">("), i):
            i = _substitution(text, i, inner)
            out.append(SUBSTITUTED)
        elif ch == "#" and (i == 0 or text[i - 1] in " \t\n;&|()"):
            end = text.find("\n", i)
            i = len(text) if end < 0 else end
        elif text.startswith("<<<", i):
            out.append(" <<< ")
            i += 3
        elif text.startswith("<<", i):
            found = HEREDOC.match(text, i)
            if not found:
                raise Unreadable("here-document")
            bodies.append((found[2] or found[3] or found[4], found[1]))
            out.append(" ")
            i = found.end()
        elif ch == "\n" and bodies:
            out.append("\n")
            i += 1
            for word, tabs in bodies:
                end = re.compile(r"^%s%s$" % ("\t*" if tabs else "", re.escape(word)), re.M).search(text, i)
                if not end:
                    raise Unreadable("here-document end")
                i = min(end.end() + 1, len(text))
            bodies = []
        else:
            depth += (ch == "(") - (ch == ")" and depth > 0)
            out.append(ch)
            i += 1
    if closer or bodies:
        raise Unreadable("open substitution or here-document")
    return "".join(out), i


def _without_message(words, parser):
    """A git command's words with the text of its message left out."""
    sub, args = parser._split_git_global_opts(words[1:])
    if words[0] != "git" or sub not in MESSAGE_VERBS:
        return words
    out, skip = words[:len(words) - len(args)], False
    for word in args:
        if skip:
            skip = False
        elif re.fullmatch(r"-[a-zA-Z]*m|--message", word):
            skip = True
        elif not re.match(r"-m.|--message=", word):
            out.append(word)
    return out


def _forms(words, parser):
    """The ways one simple command may be matched: as written, and with its wrappers taken off."""
    while words and words[-1] in (")", "}"):
        words = words[:-1]
    while words and (words[0] == "!" or words[0] in parser._NOOP_LEADING or parser._ENV_ASSIGN.match(words[0])):
        words = words[1:]
    bare = parser._strip_wrappers(words)
    while bare and (bare[0] == "!" or (bare[0] == "xargs" and len(bare) > 1 and bare[1][:1] != "-")):
        bare = parser._strip_wrappers(bare[1:])
    if bare:
        yield _without_message(bare, parser)
    if words and words != bare:
        yield words


def commands(text, parser, depth=0):
    """Every simple command visible in `text`, as words, those inside substitutions and `bash -c` too."""
    if depth > MAX_DEPTH:
        return
    inner = []
    outer, _ = _read(text, 0, None, inner)
    for piece in [outer, *inner]:
        for chain in parser._chains(piece):
            for stage in chain:
                for words in _forms([word.translate(SHOW) for word in stage], parser):
                    yield words
                    at = parser._find_dash_c(words[1:]) if Path(words[0]).name in parser._SHELLS else None
                    if at is not None and at + 2 < len(words):
                        yield from commands(words[at + 2], parser, depth + 1)


def ask_rules(root=ROOT):
    """`permissions.ask` of the checkout, its local file and the user, whichever can be read."""
    user = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
    rules = []
    for path in (root / ".claude/settings.json", root / ".claude/settings.local.json", user / "settings.json"):
        try:
            rules += json.loads(path.read_text(encoding="utf-8"))["permissions"]["ask"]
        except (OSError, ValueError, KeyError, TypeError):
            continue
    return rules


def _patterns(rules):
    """(pattern, compiled) of each Bash rule. A rule for every command is left to the prompt."""
    for rule in rules:
        found = re.fullmatch(r"Bash\((.+)\)", rule, re.S) if isinstance(rule, str) else None
        pattern = found[1] if found else ""
        if not pattern.strip("*: "):
            continue
        body, tail = pattern, ""
        if pattern.endswith(":*"):
            body, tail = pattern[:-2], r"(?:\s.*)?"
        elif pattern.endswith(" *") and pattern.count("*") == 1:
            body, tail = pattern[:-2], r"(?: .*)?"
        yield pattern, re.compile(".*".join(map(re.escape, body.split("*"))) + tail, re.S)


def _advice(pattern, words):
    if words[0] == "rm":
        return LEAVE
    if words[0] != "git":
        return GENERAL
    named = re.findall(r"(?<![\w/-])[a-z][a-z-]*", pattern[3:])
    verb = next((word for word in named if word in ADVICE), None)
    if verb is None:
        return GENERAL
    rest = words[1:]
    while len(rest) > 1 and rest[0].startswith("-"):
        rest = rest[2 if rest[0] in ("-C", "-c") else 1:]
    sub, args = (rest[0], rest[1:]) if rest else (verb, [])
    flag = pattern.replace("*", " ").split()[-1]
    if sub != verb or (verb in ("branch", "push") and flag.startswith("-")
                       and not any(arg.startswith(flag) for arg in args)):
        return (f"Only a name in this 'git {sub}' matches, not what it does: spell that argument another way "
                "(a commit id, a full path).")
    if verb == "branch" and re.search(r" (-D|-d|--delete)", " ".join(words)):
        return LEAVE
    if verb in ("update-ref", "symbolic-ref") and {"-d", "--delete"} & set(args):
        return LEAVE
    if verb == "rebase" and {"--continue", "--abort", "--skip", "--quit"} & set(args):
        return LEAVE
    if verb == "checkout" and flag == "-B":
        return MOVE
    if verb == "checkout" and flag == "--orphan":
        return GENERAL
    return ADVICE[verb]


def refusal(pattern, words):
    """The reason given to the agent: the rule, the form without a prompt, the way to ask on purpose."""
    shown = pattern if len(pattern) <= MAX_PATTERN else pattern[:MAX_PATTERN - 1] + "…"
    way = f"To ask a person anyway: line 1 '{ASK_LINE}<reason>'."
    if words[0] == "git":
        way = f"To ask a person anyway: line 1 '{BRIT_LINE}<reason>', line 2 '{ASK_LINE}<reason>'."
    return f"Ask rule `{shown}` would hold this session at a prompt. {_advice(pattern, words)} {way}"


def _declared(line, prefix):
    line = line.strip()
    return line.startswith(prefix) and len(line[len(prefix):].strip()) >= MIN_REASON


def asks_on_purpose(command):
    first, second = (command.split("\n", 2) + ["", ""])[:2]
    return _declared(first, ASK_LINE) or (_declared(first, BRIT_LINE) and _declared(second, ASK_LINE))


def decide(command, rules):
    """The refusal for this command under these ask rules, or None to stay silent."""
    # The first word of a rule must be in the command somewhere, which spares most calls the reader.
    patterns = [(pattern, rule) for pattern, rule in _patterns(rules)
                if re.split(r"[\s*:]", pattern, maxsplit=1)[0] in command]
    if not patterns or asks_on_purpose(command):
        return None
    try:
        for words in commands(command, _reader()):
            line = " ".join(words)
            for pattern, rule in patterns:
                if rule.fullmatch(line):
                    return refusal(pattern, words)
    except Unreadable:
        pass
    return None


def main():
    try:
        if os.environ.get("ASK_LIST_PUSHBACK") == "off":
            return 0
        event = json.loads(sys.stdin.buffer.read())
        command = event["tool_input"]["command"]
        if event["tool_name"] != "Bash" or not isinstance(command, str):
            return 0
        reason = decide(command, ask_rules())
        if reason:
            print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse",
                                                     "permissionDecision": "deny",
                                                     "permissionDecisionReason": reason}}))
    except Exception:
        pass  # the prompt is still behind this hook
    return 0


if __name__ == "__main__":
    sys.exit(main())
