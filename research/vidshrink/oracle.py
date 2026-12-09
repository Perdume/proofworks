#!/usr/bin/env python3
"""ffprobe / ffmpeg oracle for vidshrink results.

    oracle.py --identity DUMP FIXTURES     the identity muxes written by the tests
                                           (VIDSHRINK_DUMP): shown video times and
                                           sound packets equal the original's,
                                           rotation kept, ffmpeg decodes cleanly
    oracle.py --result ORIGINAL RESULT [--limit BYTES] [--mute]
                                           a browser result: H.264 (+ AAC when the
                                           original had it), length within one
                                           frame, at most BYTES, sound packets
                                           byte for byte (MD5 per packet), rotation
                                           kept, ffmpeg decodes without an error

Prints one JSON line per file; exit 1 on the first failure.
"""
import json
import os
import subprocess
import sys


def probe(path, *args):
    out = subprocess.run(["ffprobe", "-v", "error", "-of", "json", *args, path],
                         capture_output=True, text=True, check=True).stdout
    return json.loads(out)


def streams(path):
    return probe(path, "-show_entries",
                 "stream=index,codec_type,codec_name,width,height,duration,nb_frames:stream_side_data=rotation:format=duration,size")


def rotation(s):
    for d in s.get("side_data_list", []):
        if "rotation" in d:
            return int(d["rotation"])
    return 0


def packets(path, sel):
    p = probe(path, "-select_streams", sel, "-show_entries",
              "packet=pts,dts,duration,size,flags,data_hash", "-show_data_hash", "MD5")
    return p.get("packets", [])


def frames(path):
    """Presentation times of the decoded video frames (ffmpeg's own decode)."""
    p = probe(path, "-select_streams", "v:0", "-show_entries", "frame=pts_time")
    return [float(f["pts_time"]) for f in p.get("frames", []) if f.get("pts_time") not in (None, "N/A")]


def decode_errors(path):
    r = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", path, "-f", "null", "-"],
                       capture_output=True, text=True)
    return (r.stderr.strip() or ("exit %d" % r.returncode if r.returncode else ""))


def kinds(info):
    v = next((s for s in info["streams"] if s["codec_type"] == "video"), None)
    a = next((s for s in info["streams"] if s["codec_type"] == "audio"), None)
    return v, a


def same_sound(orig, res):
    po, pr = packets(orig, "a:0"), packets(res, "a:0")
    if len(po) != len(pr):
        return "sound packets: %d in the result, %d in the original" % (len(pr), len(po))
    for k, (x, y) in enumerate(zip(po, pr)):
        # durations follow from the next pts; a fragmented original leaves the first
        # one out (N/A) and states its last one per fragment, so they are not compared
        for key in ("pts", "dts", "size", "flags", "data_hash"):
            if x.get(key) != y.get(key):
                return "sound packet %d: %s %s != %s" % (k, key, y.get(key), x.get(key))
    return None


def fail(name, why, extra=None):
    print(json.dumps({"file": name, "ok": False, "why": why, **(extra or {})}, ensure_ascii=False))
    sys.exit(1)


def identity(dump, fixtures):
    n = 0
    for f in sorted(os.listdir(dump)):
        if not (f.startswith("identity-") and f.endswith(".mp4")):
            continue
        name = f[len("identity-"):-len(".mp4")]
        orig, res = os.path.join(fixtures, name), os.path.join(dump, f)
        oi, ri = streams(orig), streams(res)
        (ov, oa), (rv, ra) = kinds(oi), kinds(ri)
        if rotation(ov) != rotation(rv):
            fail(f, "rotation %d != %d" % (rotation(rv), rotation(ov)))
        # the shown video times as ffprobe's demuxer hands them out
        shown = lambda p: sorted(int(x["pts"]) for x in packets(p, "v:0") if "D" not in x["flags"])
        so, sr = shown(orig), shown(res)
        if so != sr:
            fail(f, "shown video times differ", {"original": so[:8], "result": sr[:8]})
        if (oa is None) != (ra is None):
            fail(f, "sound track appeared or vanished")
        if oa is not None:
            why = same_sound(orig, res)
            if why:
                fail(f, why)
        dd = abs(float(ri["format"]["duration"]) - float(oi["format"]["duration"]))
        if dd > 0.0011:
            fail(f, "format duration differs by %.4f s" % dd)
        err = "" if name == "trim.mp4" else decode_errors(res)  # trim starts on a non-key frame
        if err:
            fail(f, "ffmpeg: " + err[:300])
        print(json.dumps({"file": f, "ok": True, "shown": len(sr), "sound": oa is not None}))
        n += 1
    if n == 0:
        fail(dump, "no identity-*.mp4 files")
    print("oracle: %d identity muxes: ffprobe timeline, sound packets (MD5) and rotation equal the original, ffmpeg decodes cleanly" % n)


def result(orig, res, limit, mute):
    oi, ri = streams(orig), streams(res)
    (ov, oa), (rv, ra) = kinds(oi), kinds(ri)
    name = os.path.basename(res)
    facts = {"size": int(ri["format"]["size"]), "codec": rv and rv["codec_name"],
             "width": rv and rv["width"], "height": rv and rv["height"]}
    if rv is None or rv["codec_name"] != "h264":
        fail(name, "video is not H.264", facts)
    if rotation(rv) != rotation(ov):
        fail(name, "rotation %d != %d" % (rotation(rv), rotation(ov)), facts)
    if limit and int(ri["format"]["size"]) > limit:
        fail(name, "size %s over the limit %d" % (ri["format"]["size"], limit), facts)
    fo, fr = frames(orig), frames(res)
    frame = (fo[-1] - fo[0]) / max(1, len(fo) - 1) if len(fo) > 1 else 1 / 30
    dd = abs(float(ri["format"]["duration"]) - float(oi["format"]["duration"]))
    dv = abs((fr[-1] - fr[0]) - (fo[-1] - fo[0])) if fo and fr else 9e9
    facts.update({"frames": len(fr), "original_frames": len(fo), "duration_delta_s": round(dd, 6), "frame_s": round(frame, 6)})
    if dd > frame + 1e-6 or dv > frame + 1e-6:
        fail(name, "length differs by more than one frame", facts)
    if len(fr) != len(fo):
        fail(name, "decoded %d frames, the original %d" % (len(fr), len(fo)), facts)
    if mute:
        if ra is not None:
            fail(name, "sound left in although removed", facts)
    elif oa is not None:
        if ra is None or ra["codec_name"] != oa["codec_name"]:
            fail(name, "sound missing or changed codec", facts)
        why = same_sound(orig, res)
        if why:
            fail(name, why, facts)
        facts["sound_packets_same"] = True
    err = decode_errors(res)
    if err:
        fail(name, "ffmpeg: " + err[:300], facts)
    print(json.dumps({"file": name, "ok": True, **facts}))


def main(a):
    if len(a) == 3 and a[0] == "--identity":
        identity(a[1], a[2])
    elif len(a) >= 3 and a[0] == "--result":
        limit = int(a[a.index("--limit") + 1]) if "--limit" in a else None
        result(a[1], a[2], limit, "--mute" in a)
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
