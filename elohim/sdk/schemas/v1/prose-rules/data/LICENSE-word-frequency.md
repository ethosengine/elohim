# word-frequency.tsv: source and licence

`word-frequency.tsv` is derived from **wordfreq 3.1.1** by Robyn Speer
(<https://github.com/rspeer/wordfreq>), English "large" list, every word of lowercase a-z and
apostrophe with a Zipf value of 2.0 or more. `build-word-frequency.py` beside it rebuilds it.

The wordfreq code is Apache-2.0. Its data, and so this file, is licensed under the Creative
Commons Attribution-ShareAlike 4.0 license (<https://creativecommons.org/licenses/by-sa/4.0/>).
Changes made here: the list was cut at Zipf 2.0, limited to words of a-z and the apostrophe, and
written as `word<TAB>zipf_permille` (Zipf × 1000). This file may be redistributed under
CC BY-SA 4.0 with the attributions below.

## Attributions wordfreq asks for

Quoted from wordfreq's README (3.1.1), "License":

> `wordfreq` is freely redistributable under the Apache license (see
> `LICENSE.txt`), and it includes data files that may be
> redistributed under a Creative Commons Attribution-ShareAlike 4.0
> license (<https://creativecommons.org/licenses/by-sa/4.0/>).
>
> `wordfreq` contains data extracted from Google Books Ngrams
> (<http://books.google.com/ngrams>) and Google Books Syntactic Ngrams
> (<http://commondatastorage.googleapis.com/books/syntactic-ngrams/index.html>).
> The terms of use of this data are:
>
>     Ngram Viewer graphs and data may be freely used for any purpose, although
>     acknowledgement of Google Books Ngram Viewer as the source, and inclusion
>     of a link to http://books.google.com/ngrams, would be appreciated.
>
> `wordfreq` also contains data derived from the following Creative Commons-licensed
> sources:
>
> - The Leeds Internet Corpus, from the University of Leeds Centre for Translation
>   Studies (<http://corpus.leeds.ac.uk/list.html>)
>
> - Wikipedia, the free encyclopedia (<http://www.wikipedia.org>)
>
> - ParaCrawl, a multilingual Web crawl (<https://paracrawl.eu>)
>
> It contains data from OPUS OpenSubtitles 2018
> (<http://opus.nlpl.eu/OpenSubtitles.php>), whose data originates from the
> OpenSubtitles project (<http://www.opensubtitles.org/>) and may be used with
> attribution to OpenSubtitles.
>
> It contains data from various SUBTLEX word lists: SUBTLEX-US, SUBTLEX-UK,
> SUBTLEX-CH, SUBTLEX-DE, and SUBTLEX-NL, created by Marc Brysbaert et al.
> (see citations below) and available at
> <http://crr.ugent.be/programs-data/subtitle-frequencies>.
>
> I (Robyn Speer) have obtained permission by e-mail from Marc Brysbaert to
> distribute these wordlists in wordfreq, to be used for any purpose, not just
> for academic use, under these conditions:
>
> - Wordfreq and code derived from it must credit the SUBTLEX authors.
> - It must remain clear that SUBTLEX is freely available data.

So, as those conditions ask: this list credits the SUBTLEX authors (Marc Brysbaert et al.), and
SUBTLEX is freely available data (<http://crr.ugent.be/programs-data/subtitle-frequencies>).
The data also credits Google Books Ngram Viewer (<http://books.google.com/ngrams>) and
OpenSubtitles (<http://www.opensubtitles.org/>).

## Citation

Quoted from wordfreq's README, "Citing wordfreq":

> Robyn Speer. (2022). rspeer/wordfreq: v3.0 (v3.0.2). Zenodo. https://doi.org/10.5281/zenodo.7199437

wordfreq's README lists the works it is built on under "Citations to work that wordfreq is
built on"; the SUBTLEX papers among them are Brysbaert & New (2009), Brysbaert et al. (2011),
Cai & Brysbaert (2010), Keuleers, Brysbaert & New (2010) and van Heuven et al. (2014).
