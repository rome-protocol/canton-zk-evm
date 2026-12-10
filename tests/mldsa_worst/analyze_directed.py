import csv, math, sys, collections, statistics
RATIO = 2669.6
BASE0 = {0x12: 23835, 0x13: 37196, 0x14: 56608}
rows = list(csv.DictReader(open(sys.argv[1])))
for addr in (0x12, 0x13, 0x14):
    rs = [r for r in rows if int(r["addr"]) == addr]
    print("level %#x" % addr)
    for cls in ("15", "16", "17", "18", "19"):
        c = [(int(r["key"]), int(r["units"])) for r in rs if r["class"] == cls]
        us = [u for _, u in c]
        g = math.ceil(max(us) / RATIO) - BASE0[addr]
        print("  class %s: n=%d min %d mean %.0f max %d  worst excess over base0: %d gas" % (cls, len(c), min(us), statistics.mean(us), max(us), g))
        if cls in ("15", "16"):
            c.sort(reverse=True)
            print("     top scores (score:units):", " ".join("%d:%d" % x for x in c[:8]), " ... lowest", " ".join("%d:%d" % x for x in c[-3:]))
