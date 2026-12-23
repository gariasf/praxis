#!/usr/bin/env bash
# Lists each "since", "until" or "built" followed by a date other than today's
# that a branch adds, for its author to check with `git log -S` before the
# merge. It judges nothing: a listed date may be right.
# Usage: behaviour-dates.sh [<base> [<head> [<today>]]]
# By default the branch at HEAD since it left origin/main, <base>, and today
# as YYYY-MM-DD. Prints one line per clause, or that there is none.
set -euo pipefail

head="${2:-HEAD}"
base=$(git merge-base "${1:-origin/main}" "$head")
today="${3:-$(date +%F)}"

changed_paths=$(git -c core.quotePath=false diff --find-renames --diff-filter=AMR --name-status "$base" "$head" -- \
  ':/*.md' ':/*.rs' ':/*.wgsl' ':/*.sh' ':(top,exclude)docs/audit/m*' ':(top,exclude)docs/audit/strategy' \
  ':(top,exclude)scripts/behaviour-dates-test.sh')

printf '%s' "${changed_paths:+$changed_paths$'\n'}" |
  perl -CSDA -e '
    use strict;
    use warnings;
    my ($base, $head, $today) = @ARGV;
    my $listed = 0;

    # Clauses rather than lines: a paragraph of these documents is one line.
    sub clauses {
      my ($revision, $path) = @_;
      open(my $file, "-|:encoding(UTF-8)", "git", "show", "$revision:$path") or die "git show: $!";
      my $text = do { local $/; <$file> } // "";
      close($file) or die "git show $revision:$path failed\n";
      $text =~ s/\]\([^)]*\)/]/g;
      my %count;
      while ($text =~ /\b((?:since|until|built)\b(?:(?!\b(?:since|until|built|amended|decided|accepted|timed|measured)\b)[^.;]){0,60}?(\d{4}-\d\d-\d\d))/gi) {
        my ($clause, $day) = ($1, $2);
        $clause =~ s/\s+/ /g;
        $count{$clause}++ if $day ne $today;
      }
      return %count;
    }

    while (my $line = <STDIN>) {
      chomp $line;
      my ($status, @paths) = split /\t/, $line;
      my $path = $paths[-1];
      my %before = $status eq "A" ? () : clauses($base, $paths[0]);
      my %after = clauses($head, $path);
      for my $clause (sort keys %after) {
        for (1 .. $after{$clause} - ($before{$clause} // 0)) {
          print "$path: \"$clause\"\n";
          $listed++;
        }
      }
    }
    print "no behaviour date but today\x27s, $today\n" unless $listed;
  ' "$base" "$head" "$today"
