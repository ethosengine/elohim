#!/usr/bin/env python3
"""Rebuild word-frequency.tsv, the rare-word rule's pinned list, from wordfreq.

Built with wordfreq 3.1.1 (Robyn Speer), English "large" list. The data is CC BY-SA 4.0;
see LICENSE-word-frequency.md beside this script.

    python3 -m pip install --target /var/tmp/wf wordfreq==3.1.1
    PYTHONPATH=/var/tmp/wf python3 build-word-frequency.py > word-frequency.tsv

Each line is `word<TAB>zipf_permille`: the Zipf value (log10 of frequency per billion words)
times 1000. wordfreq stores each word in a centibel bucket i (frequency 10^(-i/100)), so the
Zipf value is 9 - i/100 and zipf_permille = 9000 - 10*i, exact. Only words of lowercase a-z and
the straight apostrophe are kept, each at its highest bucket, sorted by word, down to a Zipf
cut of 2.0. After a rebuild, pin the file's CID in ../prose-rare-words.json.
"""

import re
import sys
from importlib.metadata import version

import wordfreq

EXPECTED_VERSION = "3.1.1"
CUT_ZIPF_PERMILLE = 2000
WORD = re.compile(r"^[a-z']+$")


def main() -> None:
    found = version("wordfreq")
    if found != EXPECTED_VERSION:
        sys.exit(f"wordfreq {found} installed; this list is built from {EXPECTED_VERSION}")
    words: dict[str, int] = {}
    for bucket, members in enumerate(wordfreq.get_frequency_list("en", "large")):
        zipf_permille = 9000 - 10 * bucket
        if zipf_permille < CUT_ZIPF_PERMILLE:
            break
        for word in members:
            if WORD.match(word) and any(c.isalpha() for c in word):
                words[word] = max(words.get(word, 0), zipf_permille)
    out = sys.stdout
    out.write(
        f"# wordfreq {EXPECTED_VERSION} (Robyn Speer), English large list, Zipf >= "
        f"{CUT_ZIPF_PERMILLE / 1000:.1f}; data CC BY-SA 4.0, see LICENSE-word-frequency.md\n"
    )
    for word in sorted(words):
        out.write(f"{word}\t{words[word]}\n")


if __name__ == "__main__":
    main()
