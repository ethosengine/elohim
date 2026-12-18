#!/usr/bin/env bash
# Selection shadow for the orchestrator's Rust Style Gate stage: the first rung of station
# CD-ci-stage-selection (genesis/orchestrator/.epr-meta/push-gate-pays-once.stations.md).
# rust-style-ci.sh calls it once before its paid run and once after. It decides nothing: the
# stage runs exactly as before and exits with the paid run's status whatever this prints or
# returns, including when this script is missing or fails (rust-style-ci-shadow.test.mjs).
#
# `before <repository root> <rust-style-ci.sh>` prints one line on stderr and the verdict word
# (would-skip, would-run or unmeasured) on stdout:
#   rust-style selection shadow: would-skip (0 of the gate's declared paths changed in <base>..<head>)
#   rust-style selection shadow: would-run (<n> changed in <base>..<head>, first: <path>)
#   rust-style selection shadow: unmeasured (<why>)
# Unmeasured counts as would-run: no baseline, a baseline outside the clone, an unreadable
# manifest, or any error here.
#
# The declared paths are the `rust-style` gate project's inputs.sources and inputs.buildProcess,
# read from the tracked build-manifest.json that declares it, so this script and the manifest
# cannot drift. A change to that manifest is a would-run as well: it may change the closure read.
# Globs are read as CI reads them (graph-walker.mjs ciGlobMatch, ported from build-graph.groovy
# matchesGlob): dotfiles match and `**/` is any directory prefix. That is at least as broad as the
# local selector's picomatch reading. A pattern using other glob syntax is unmeasured.
# The changed paths are the union of the tree diff <base>..<head>, the diff from their merge base,
# and every path a commit in <base>..<head> touched.
# The base is rust-style-ci.sh's own (`--print-base`), resolved with its unshallow fetch turned
# off: a baseline outside the clone is unmeasured here, and the paid run still fetches it.
#
# Runs on what the official Rust image holds before rust-style-ci.sh installs Node: bash, git, and
# perl with its core JSON::PP module (Debian's git package depends on perl).
#
# `after <verdict> <paid exit status>` prints one line on stderr. A would-skip followed by a
# non-zero paid run is the DISAGREE line the station's ten runs are counted from.
set -u

style_say() { printf 'rust-style selection shadow: %s\n' "$*" >&2; }

style_shadow_before() {
  local root="$1" ci="$2" scratch base head merge_base err verdict
  style_unmeasured() {
    style_say "unmeasured ($1)"
    printf 'unmeasured\n'
  }
  command -v git >/dev/null 2>&1 || { style_unmeasured 'git is not installed'; return 0; }
  command -v perl >/dev/null 2>&1 || { style_unmeasured 'perl is not installed'; return 0; }
  scratch="$(mktemp -d 2>/dev/null)" || { style_unmeasured 'no scratch directory'; return 0; }
  # shellcheck disable=SC2064
  trap "rm -rf '$scratch'" RETURN

  if ! base="$(RUST_STYLE_CI_NO_FETCH=1 bash "$ci" --print-base 2>"$scratch/base.err")" || [[ -z "$base" ]]; then
    err="$(grep -v '^$' "$scratch/base.err" | tail -n 1)"
    style_unmeasured "no trusted baseline: ${err:-rust-style-ci.sh --print-base failed}"
    return 0
  fi
  if ! head="$(git -C "$root" rev-parse --verify --quiet 'HEAD^{commit}')"; then
    style_unmeasured 'HEAD is not a readable commit'
    return 0
  fi
  (
    git -C "$root" diff --no-renames --name-only -z "$base" "$head" || exit 1
    if merge_base="$(git -C "$root" merge-base "$base" "$head" 2>/dev/null)" && [[ "$merge_base" != "$base" ]]; then
      git -C "$root" diff --no-renames --name-only -z "$merge_base" "$head" || exit 1
    fi
    git -C "$root" log --no-renames --name-only -z --format= "$base..$head" || exit 1
  ) >"$scratch/paths" 2>"$scratch/paths.err" || {
    style_unmeasured "changed paths unreadable in ${base:0:12}..${head:0:12}: $(tail -n 1 "$scratch/paths.err")"
    return 0
  }
  if ! git -C "$root" ls-files -z -- '*build-manifest.json' >"$scratch/manifests" 2>"$scratch/manifests.err"; then
    style_unmeasured "manifests unlisted: $(tail -n 1 "$scratch/manifests.err")"
    return 0
  fi
  verdict="$(perl -MJSON::PP -e '
    use strict; use warnings;
    my ($root, $range, $paths_file, $manifests_file) = @ARGV;
    sub slurp { my ($p) = @_; open my $fh, "<:raw", $p or die "cannot read $p: $!\n"; local $/; my $b = <$fh>; return defined $b ? $b : "" }
    my ($where, $project);
    for my $m (grep { length } split /\0/, slurp($manifests_file)) {
      my $doc = eval { JSON::PP->new->decode(slurp("$root/$m")) };
      unless (defined $doc) { (my $e = $@) =~ s/\s+at .*//s; die "unreadable manifest $m: $e\n" }
      my $p = ref $doc eq "HASH" && ref $doc->{gate} eq "HASH" && ref $doc->{gate}{projects} eq "HASH"
        ? $doc->{gate}{projects}{"rust-style"} : undef;
      next unless defined $p;
      die "gate project rust-style is declared in both $where and $m\n" if defined $where;
      ($where, $project) = ($m, $p);
    }
    die "no tracked build-manifest.json declares gate project rust-style\n" unless defined $where;
    my $in = ref $project eq "HASH" ? $project->{inputs} : undef;
    die "rust-style in $where declares no inputs\n" unless ref $in eq "HASH";
    my @declared;
    for my $kind ("sources", "buildProcess") {
      next unless defined $in->{$kind};
      die "rust-style inputs.$kind in $where is not a list\n" unless ref $in->{$kind} eq "ARRAY";
      for my $g (@{ $in->{$kind} }) {
        die "rust-style inputs.$kind in $where holds a non-string\n" if ref $g or !defined $g;
        # rakia-core strip_function_suffix: a final @identifier after a non-empty path.
        $g =~ s/(?<=.)\@[A-Za-z][A-Za-z0-9_]*\z// if $kind eq "buildProcess";
        push @declared, $g;
      }
    }
    die "rust-style in $where declares no paths\n" unless @declared;
    my @res = map {
      my $g = $_;
      die "declared pattern \"$g\" uses glob syntax this shadow does not read\n" if $g =~ m{[^A-Za-z0-9_./*?\@+-]};
      $g =~ s{\A\./}{};
      my $re = "";
      while (length $g) {
        if    ($g =~ s{\A\*\*/}{}) { $re .= "(?:.+/)?" }
        elsif ($g =~ s{\A\*\*}{})  { $re .= ".*" }
        elsif ($g =~ s{\A\*}{})    { $re .= "[^/]*" }
        elsif ($g =~ s{\A\?}{})    { $re .= "[^/]" }
        else  { $g =~ s{\A(.)}{}s; $re .= quotemeta $1 }
      }
      qr/\A(?:$re)\z/s;
    } @declared;
    my %seen;
    my @changed = sort grep { length && !$seen{$_}++ } split /\0/, slurp($paths_file);
    my @hits = grep { my $f = $_; $f eq $where || grep { $f =~ $_ } @res } @changed;
    if (@hits) {
      printf "would-run\t%d changed in %s, first: %s\n", scalar @hits, $range, $hits[0];
    } else {
      printf "would-skip\t0 of the gate%ss declared paths changed in %s\n", chr(39), $range;
    }
  ' "$root" "${base:0:12}..${head:0:12}" "$scratch/paths" "$scratch/manifests" 2>"$scratch/perl.err")" || {
    style_unmeasured "$(grep -v '^$' "$scratch/perl.err" | tail -n 1)"
    return 0
  }
  case "$verdict" in
    would-skip$'\t'* | would-run$'\t'*)
      style_say "${verdict%%$'\t'*} (${verdict#*$'\t'})"
      printf '%s\n' "${verdict%%$'\t'*}"
      ;;
    *) style_unmeasured 'the path reader printed no verdict' ;;
  esac
}

style_shadow_after() {
  local verdict="$1" rc="$2"
  case "$verdict" in
    would-skip)
      if [[ "$rc" == 0 ]]; then
        style_say 'agree (would-skip; the paid run passed)'
      else
        style_say "DISAGREE (would-skip; the paid run exited $rc)"
      fi
      ;;
    would-run) style_say "agree (would-run; the paid run exited $rc)" ;;
    *) style_say "agree (unmeasured counts as would-run; the paid run exited $rc)" ;;
  esac
}

case "${1:-}" in
  before) style_shadow_before "${2:?repository root}" "${3:?rust-style-ci.sh path}" ;;
  after) style_shadow_after "${2:-unmeasured}" "${3:?paid exit status}" ;;
  *) echo "usage: rust-style-ci-shadow.sh before <root> <ci script> | after <verdict> <rc>" >&2; exit 2 ;;
esac
exit 0
