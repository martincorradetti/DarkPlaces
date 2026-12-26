#!/bin/bash
# profile.sh: CPU profile of the four scenarios for the engines c and rust: two runs each, and one with
# call stacks. Summaries in $X/out/profile-{c,rust}. About 25 minutes.
# Needs perf (linux-tools), llvm-symbolizer (llvm), xvfb, xdotool, imagemagick, binutils, and
#   sysctl kernel.perf_event_paranoid=1
: "${X:?}"; h=$(cd "$(dirname "$0")" && pwd); T=${T:-40}
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
A="-F 1999 -e cpu-clock" G="-F 399 -e cpu-clock --call-graph dwarf,12288"
one() { # engine, name of the run, seconds, perf arguments; two scenarios at a time
  DISPLAY_NUMBER=53 "$h"/run.sh $1 dm  $1-dm_$2  $3 "$4" & DISPLAY_NUMBER=54 "$h"/run.sh $1 demo $1-demo_$2 $3 "$4" & wait
  DISPLAY_NUMBER=53 "$h"/run.sh $1 ctf $1-ctf_$2 $3 "$4" & DISPLAY_NUMBER=54 "$h"/run.sh $1 cts  $1-cts_$2  $3 "$4" & wait; }
one c 1 $T "$A"; one rust 1 $T "$A"; one rust 2 $T "$A"; one c 2 $T "$A"
one c g 25 "$G"; one rust g 25 "$G"
for e in c rust; do
  d=$X/out/profile-$e; mkdir -p $d/out; rm -rf $d/out/*
  for r in "$X"/out/$e-{demo,dm,ctf,cts}_{1,2,g}; do ln -s "$r" $d/out/$(basename "$r" | sed "s/^$e-//"); done
  ( cd $d; export EX=$X/bin/$e; python3 "$h"/an.py {demo,dm,ctf,cts}_{1,2}; python3 "$h"/cg.py {demo,dm,ctf,cts}_g > out/callers.txt; python3 "$h"/final.py > summary.txt )
  mv $d/out/{functions,subsystems}.csv $d/; head -14 $d/summary.txt
done
