#!/bin/bash
# run.sh ENGINE SCENARIO NAME SECONDS [perf arguments]
# Plays one scenario with the engine $X/bin/ENGINE and measures for SECONDS after a warm-up.
# Results in $X/out/NAME: rate (frames, CPU ticks), mem, frames.t (when each frame ended), log,
# pictures, and perf.data if there are arguments for perf.
# Settings: DISPLAY_NUMBER (default 53), NODRAW=0 to draw with Mesa's software OpenGL, CFG and EXTRA for own scenarios.
: "${X:?}"; e=$X/bin/$1 sc=$2 n=$3 T=$4 pa=$5; o=$X/out/$n; D=:${DISPLAY_NUMBER:-53}
case $X in /*) ;; *) echo "X has to be an absolute path"; exit 1;; esac
perf=${PERF:-$(ls /usr/lib/linux-tools-*/perf 2>/dev/null | tail -1)}
W=30 READY='changed name to|Tester.*connected'
case $sc in
  dm)   A="+g_maxplayers 10 +bot_number 8 +skill 5 +defer 12 goplay +map stormkeep";;
  cts)  A="+gametype cts +defer 12 goplay +map leave_em_behind";;
  ctf)  A="+g_maxplayers 14 +bot_number 10 +skill 5 +gametype ctf +defer 20 gowatch +map runningmanctf"; W=35;;
  demo) A="+timedemo demos/the-big-keybench.dem"; W=3 READY='timedemo|connected';;
  changes) A="+g_maxplayers 10 +bot_number 8 +skill 5 +exec $CFG +map stormkeep"; W=5;;
  *) echo "unknown scenario $sc"; exit 1;;
esac
rm -rf "$o"; mkdir -p "$o/user/data"; cp "$X"/s/*.cfg "$o/user/data/"
Xvfb $D -screen 0 1280x720x24 >/dev/null 2>&1 & x=$!; sleep 1
export DISPLAY=$D SDL_AUDIODRIVER=dummy SDL_VIDEODRIVER=x11
E="FRAMECNT=$o/frames LD_PRELOAD=$X/s/frames.so"; if [ "${NODRAW:-1}" = 1 ]; then E="$E NODRAW=1"; else unset NODRAW; fi
frames() { od -An -tu4 -N4 "$o/frames"; }
cd "$X/base"; t=$(date +%s%N)
env $E "$e" -xonotic -basedir "$X/base" -userdir "$o/user" $EXTRA +vid_fullscreen 0 +vid_desktopfullscreen 0 +vid_width 1280 +vid_height 720 \
  +vid_vsync 0 +cl_maxidlefps 250 +_cl_name Tester +cl_curl_enabled 0 +g_campaign 0 +g_playerstats_gamereport_uri "" \
  +g_playerstats_playerbasic_uri "" +g_playerstats_playerdetail_uri "" $A > "$o/log" 2>&1 </dev/null & p=$!
for i in $(seq 900); do sleep 0.1; grep -qaE "$READY" "$o/log" && break; kill -0 $p 2>/dev/null || break; done
echo "$n ready after $(( ($(date +%s%N)-t)/1000000 )) ms" | tee "$o/ready"
xdotool search --onlyvisible --name Xonotic windowfocus >/dev/null 2>&1
sleep ${WARM:-$W}
f0=$(frames); date +%s.%N > "$o/t0"; s0=$(awk '{print $14+$15}' /proc/$p/stat)
if [ -n "$pa" ]; then $perf record $pa -p $p -o "$o/perf.data" -- sleep $T > "$o/perf.log" 2>&1; else sleep $T; fi
s1=$(awk '{print $14+$15}' /proc/$p/stat); date +%s.%N > "$o/t1"; f1=$(frames)
echo "$n frames $((f1-f0)) in $(echo "$(cat "$o/t1")-$(cat "$o/t0")" | bc) s; cpu ticks $((s1-s0))" | tee "$o/rate"
import -window root "$o/end.png" 2>/dev/null
grep -E "^(Vm(HWM|RSS|Data)|RssAnon)" /proc/$p/status > "$o/mem"
kill -0 $p 2>/dev/null || echo "$n: the engine ended early, see $o/log"
kill $p 2>/dev/null; wait $p 2>/dev/null; kill $x; wait $x 2>/dev/null; rm -rf "$o/user"
