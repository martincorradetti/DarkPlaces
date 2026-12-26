#!/bin/bash
# frametimes.sh: frame times, CPU time per frame, memory and loading time of the four scenarios, three
# runs for each engine, one after the other and in turn. Nothing else may run meanwhile. About 35 minutes.
: "${X:?}"; h=$(cd "$(dirname "$0")" && pwd); rm -rf "$X"/out/ft-*
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
for i in 1 2 3; do for s in demo dm cts ctf; do
  T=35; [ $s = demo ] && T=62; V="c rust"; [ $i = 2 ] && V="rust c"
  for e in $V; do "$h"/run.sh $e $s ft-${s}_${e}_$i $T; done
done; done
python3 "$h"/ft.py | tee "$X"/out/frame-times.txt
