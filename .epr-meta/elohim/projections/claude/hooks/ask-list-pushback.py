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
reads quotes, comments, here-documents, expansions and substitutions only. When it loses its way, the
lines before that point still count. A script file, a computed word, a shell fed by a here-document and
a list or case label over several lines are not looked into.

A here-document body is data and is never refused for its text. A message given with `-m` is part of the
command line the rules are matched against, so it is refused with the form that keeps it in a file.

RETIRE_WHEN: Claude Code can answer an unattended ask rule with a refusal by itself.
"""
import functools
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
ASSIGNMENT = re.compile(r"[A-Za-z_]\w*(?:\[[^]]*\])?\+?=")
TIMEOUT_VALUES = {"-k", "--kill-after", "-s", "--signal"}
MESSAGE_VERBS = {"commit", "tag", "notes", "merge"}
# Verbs that can do nothing an ask rule guards, so a match can only be a name or a text.
HARMLESS = {"add", "blame", "cat-file", "clone", "commit", "describe", "diff", "for-each-ref", "grep", "help",
            "log", "ls-files", "ls-tree", "merge-base", "rev-list", "rev-parse", "show", "show-ref", "status"}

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
    "submodule": "Run the command in each submodule by itself: 'git -C <submodule path> <command>'.",
    "worktree": "Use the plain 'git worktree remove <path>'. If it refuses, the tree is dirty: leave it for the steward.",
    **dict.fromkeys(("clean", "push", "filter-branch", "reflog", "gc", "stash", "rm",
                     "update-ref", "symbolic-ref"), LEAVE),
}
GENERAL = "Go on without this step and note it for the steward."


class Unreadable(Exception):
    """The command's quoting could not be followed; what is left of it passes to the prompt."""


@functools.cache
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
        elif text.startswith("${", i):
            body, i = _braced(text, i, inner, True)
            out.append(body)
        else:
            out.append(ch.translate(HIDE))
            i += 1
    raise Unreadable("double quote")


def _braced(text, i, inner, quoted=False):
    """(content without its quotes, index after it) of the `${...}` that opens at i."""
    at = i + 2
    while at < len(text):
        ch = text[at]
        if ch == "}":
            return re.sub(r"['\"\\]", " ", text[i:at + 1]).translate(HIDE), at + 1
        if ch == "\\":
            at += 2
        elif ch == '"':
            _, at = _double_quoted(text, at + 1, inner)
        elif ch == "'" and not quoted:
            at = text.find("'", at + 1) + 1 or len(text)
        elif text.startswith("${", at):
            _, at = _braced(text, at, inner, quoted)
        elif text.startswith("$(", at) or ch == "`":
            at = _substitution(text, at, inner)
        else:
            at += 1
    raise Unreadable("${")


def _arithmetic(text, i, inner):
    """The index after the `((...))` that opens at i, or None if it is a subshell in a subshell."""
    depth = 0
    for at in range(i, len(text)):
        depth += (text[at] == "(") - (text[at] == ")")
        if depth == 1 and text[at] == ")":
            if text[at + 1:at + 2] != ")":
                return None
            _read(text[i + 2:at].replace("<<", "  "), 0, None, inner)
            return at + 2
    return None


def _substitution(text, i, inner):
    """Read the substitution that opens at i into `inner`; the index after it."""
    end = _arithmetic(text, i + 1, inner) if text.startswith("$((", i) else None
    if end:
        return end
    closer, start = ("`", i + 1) if text[i] == "`" else (")", i + 2)
    body, end = _read(text, start, closer, inner)
    inner.append(body)
    return end


def _here_body(body, inner):
    """Read the substitutions of an unquoted here-document body, which the shell runs."""
    i = 0
    while i < len(body):
        if body.startswith("$(", i) or body[i] == "`":
            i = _substitution(body, i, inner)
        else:
            i += 2 if body[i] == "\\" else 1


def _read(text, i, closer, inner, out=None):
    """(text with only its commands left, index after `closer`), substitutions moved to `inner`.

    `out` receives the parts as they are read, for a caller that wants them after a failure."""
    out, bodies, depth = [] if out is None else out, [], 0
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
        elif text.startswith("${", i):
            body, i = _braced(text, i, inner)
            out.append("'" + body + "'")
        elif text.startswith("((", i) and (end := _arithmetic(text, i, inner)):
            i = end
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
            quoted = not found[4] or "\\" in found[0]
            bodies.append((found[2] or found[3] or found[4], found[1], quoted))
            out.append(" ")
            i = found.end()
        elif ch == "\n" and bodies:
            out.append("\n")
            i += 1
            for word, tabs, quoted in bodies:
                end = re.compile(r"^%s%s$" % ("\t*" if tabs else "", re.escape(word)), re.M).search(text, i)
                if not end:
                    raise Unreadable("here-document end")
                if not quoted:
                    _here_body(text[i:end.start()], inner)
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
        elif re.fullmatch(r"-[a-zA-Z]*m|--message|--trailer", word):
            skip = True
        elif not re.match(r"-m.|--message=|--trailer=", word):
            out.append(word)
    return out


def _unwrapped(words, parser):
    """The shared reader's unwrapping, plus timeout's options and any duration, which it does not know."""
    at = next((i for i, word in enumerate(words) if Path(word).name == "timeout"), None)
    if at is None or parser._strip_wrappers(words[:at]):
        return parser._strip_wrappers(words)
    at += 1
    while at < len(words) and words[at].startswith("-"):
        at += 2 if words[at] in TIMEOUT_VALUES else 1
    return _unwrapped(words[at + 1:], parser)


def _forms(words, parser):
    """The ways one simple command may be matched: as written, and with its wrappers taken off."""
    while words and words[-1] in (")", "}"):
        words = words[:-1]
    while words:
        if words[0] == "case" and "in" in words[2:]:
            words = words[words.index("in", 2) + 1:]
        elif words[0] == "function" or words[1:2] == [")"]:  # a function's name, a case arm's label
            words = words[2:]
        elif ASSIGNMENT.match(words[0]) and words[0].endswith("=") and words[1:2] == ["("]:
            words = words[words.index(")") + 1:] if ")" in words else []
        elif words[0] == "!" or words[0] in parser._NOOP_LEADING or ASSIGNMENT.match(words[0]):
            words = words[1:]
        else:
            break
    if words[:1] == ["command"] and words[1:2] in (["-v"], ["-V"]):
        return
    bare = _unwrapped(words, parser)
    while bare and (bare[0] == "!" or (bare[0] == "xargs" and len(bare) > 1 and bare[1][:1] != "-")):
        bare = _unwrapped(bare[1:], parser)
    if bare:
        yield bare
    if words and words != bare:
        yield words


def commands(text, parser, depth=0):
    """Every simple command visible in `text`, as words, those inside substitutions and `bash -c` too."""
    if depth > MAX_DEPTH:
        return
    inner, parts = [], []
    try:
        _read(text, 0, None, inner, parts)
        outer = "".join(parts)
    except Unreadable:
        outer = "".join(parts).rpartition("\n")[0]
    for piece in [outer, *inner]:
        for chain in parser._chains(piece):
            for stage in chain:
                for hidden in _forms(stage, parser):
                    words = [word.translate(SHOW) for word in hidden]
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
    sub, args = _reader()._split_git_global_opts(words[1:])
    sub = sub or verb
    flag = pattern.replace("*", " ").split()[-1]
    set_here = any(option == "-c" and verb in value for option, value in zip(words, words[1:]))
    if (sub in HARMLESS and not set_here) or (
            sub == verb and verb in ("branch", "push") and flag.startswith("-")
            and not any(arg.startswith(flag) for arg in args)):
        return (f"Only a name or text in this 'git {sub}' matches, not what it does: use a commit id or a glob "
                "for the name, a file for the text.")
    if sub != verb:
        return LEAVE
    if verb == "branch" and re.search(r" (-D|-d|--delete)", " ".join(words)):
        return LEAVE
    if verb in ("update-ref", "symbolic-ref") and {"-d", "--delete"} & set(args):
        return LEAVE
    refs = [arg for arg in args if not arg.startswith("-")]
    if verb == "symbolic-ref" and len(refs) == 1:
        return "To read a ref: 'git rev-parse --abbrev-ref <ref>'."
    if verb == "symbolic-ref" and refs[:1] == ["HEAD"]:
        return "To change branch: 'git switch <branch>'."
    if verb == "update-ref" and refs and refs[0].startswith("refs/heads/"):
        return "Make a new ref: 'git branch <new name> <id>'."
    if verb == "update-ref" and refs and refs[0].startswith("refs/remotes/"):
        return "Let the remote set it: 'git fetch <remote>'."
    if verb == "rebase" and {"--continue", "--abort", "--skip", "--quit"} & set(args):
        return LEAVE
    if verb == "checkout" and flag == "-B":
        return MOVE
    if verb == "checkout" and flag == "--orphan":
        return GENERAL
    return ADVICE[verb]


MESSAGE = "Only the message text matches: put it in a file, 'git {} -F <file>'."


def refusal(pattern, words, git=False, text=False):
    """The reason given to the agent: the rule, the form without a prompt, the way to ask on purpose.

    `git` says that another part of the call is a git command, which brit-first.py will want its line for;
    `text`, that only the text of a git message matches."""
    advice = _advice(pattern, words)
    if text:
        advice = MESSAGE.format(_reader()._split_git_global_opts(words[1:])[0])
    shown = pattern if len(pattern) <= MAX_PATTERN else pattern[:MAX_PATTERN - 1] + "…"
    way = f"To ask a person anyway: line 1 '{ASK_LINE}<reason, 12+ characters>'."
    if git or words[0] == "git":
        way = f"To ask a person anyway: line 1 '{BRIT_LINE}<reason>', line 2 '{ASK_LINE}<reason, 12+ characters>'."
    return f"Ask rule `{shown}` would hold this session at a prompt. {advice} {way}"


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
    found = list(commands(command, _reader()))
    for words in found:
        line = " ".join(words)
        for pattern, rule in patterns:
            if rule.fullmatch(line):
                return refusal(pattern, words, any(other[0] == "git" for other in found),
                               not rule.fullmatch(" ".join(_without_message(words, _reader()))))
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
