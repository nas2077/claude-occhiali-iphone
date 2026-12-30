#!/usr/bin/env python3
"""Build the relay's local road database from an OpenStreetMap extract.

    import_roads.py <extract.osm.pbf> <roads.db>     needs pyosmium (see the README)
    import_roads.py --json <roads.json> <roads.db>   standard library only; used by the tests

The JSON form is a list of {"tags": {"highway": "residential", ...}, "points": [[lon, lat], ...]}.

The database is SQLite:
    ways(id, kind, name, points)   points: little-endian int32 pairs, lon then lat, in 1e-7 degrees
    tiles(tile, way)               every TILE-degree square a way passes through
    meta(key, value)
kind is 0 motorway/trunk, 1 primary/secondary, 2 tertiary, 3 everything else.
"""
import json
import math
import os
import sqlite3
import struct
import sys
import time

TILE = 0.01          # degrees; server.mjs uses the same number
TILE_COLUMNS = 36000  # 360 / TILE
KINDS = {
    "motorway": 0, "trunk": 0,
    "primary": 1, "secondary": 1,
    "tertiary": 2,
    "unclassified": 3, "residential": 3, "living_street": 3, "service": 3,
}
SKIPPED_SERVICE = {"parking_aisle", "driveway"}


def kind_of(tags):
    """The class number of a way with these tags, or None when it is not a road to drive on."""
    highway = tags.get("highway") or ""
    base = highway[:-5] if highway.endswith("_link") else highway
    if base not in KINDS or highway == "service_link":
        return None
    if highway.endswith("_link") and base not in ("motorway", "trunk", "primary", "secondary", "tertiary"):
        return None
    if base == "service" and tags.get("service") in SKIPPED_SERVICE:
        return None
    if tags.get("area") == "yes":
        return None
    return KINDS[base]


def tile_of(lon, lat):
    return int(math.floor((lat + 90) / TILE)) * TILE_COLUMNS + int(math.floor((lon + 180) / TILE))


def tiles_of(points):
    """Every tile the bounding box of each segment touches (segments are short, so this is tight enough)."""
    found = set()
    for (lon1, lat1), (lon2, lat2) in zip(points, points[1:]):
        for row in range(int(math.floor((min(lat1, lat2) + 90) / TILE)), int(math.floor((max(lat1, lat2) + 90) / TILE)) + 1):
            for column in range(int(math.floor((min(lon1, lon2) + 180) / TILE)), int(math.floor((max(lon1, lon2) + 180) / TILE)) + 1):
                found.add(row * TILE_COLUMNS + column)
    return found


def write_database(target, roads, source=""):
    """Write roads, an iterable of (tags, [(lon, lat), ...]), to a new database at target. Returns the way count."""
    partial = target + ".partial"
    for stale in (partial, partial + "-journal"):
        if os.path.exists(stale):
            os.remove(stale)
    db = sqlite3.connect(partial)
    db.executescript("""
        PRAGMA journal_mode = OFF;
        PRAGMA synchronous = OFF;
        CREATE TABLE ways (id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, name TEXT, points BLOB NOT NULL);
        CREATE TABLE tiles (tile INTEGER NOT NULL, way INTEGER NOT NULL, PRIMARY KEY (tile, way)) WITHOUT ROWID;
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
    """)
    count = 0
    west, south, east, north = 180.0, 90.0, -180.0, -90.0
    for tags, points in roads:
        kind = kind_of(tags)
        if kind is None:
            continue
        points = [(float(lon), float(lat)) for lon, lat in points]
        points = [p for i, p in enumerate(points) if i == 0 or p != points[i - 1]]
        if len(points) < 2:
            continue
        count += 1
        flat = [round(value * 1e7) for point in points for value in point]
        db.execute("INSERT INTO ways VALUES (?, ?, ?, ?)",
                   (count, kind, tags.get("name") or None, struct.pack(f"<{len(flat)}i", *flat)))
        db.executemany("INSERT INTO tiles VALUES (?, ?)", [(tile, count) for tile in tiles_of(points)])
        west = min(west, min(p[0] for p in points))
        east = max(east, max(p[0] for p in points))
        south = min(south, min(p[1] for p in points))
        north = max(north, max(p[1] for p in points))
    db.executemany("INSERT INTO meta VALUES (?, ?)", [
        ("format", "1"),
        ("tile", repr(TILE)),
        ("ways", str(count)),
        ("bounds", json.dumps([west, south, east, north] if count else [])),
        ("source", os.path.basename(source)),
        ("imported", time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())),
    ])
    db.commit()
    db.close()
    os.replace(partial, target)  # the relay sees either the old database or the whole new one
    return count


def from_json(source):
    with open(source, encoding="utf-8") as handle:
        for road in json.load(handle):
            yield road.get("tags") or {}, road["points"]


def from_pbf(source):
    try:
        import osmium
    except ImportError:
        sys.exit("pyosmium is not installed for this Python. See relay/README.md for the venv to use.")
    ways = (osmium.FileProcessor(source, osmium.osm.NODE | osmium.osm.WAY)
            .with_locations()
            .with_filter(osmium.filter.EntityFilter(osmium.osm.WAY))
            .with_filter(osmium.filter.KeyFilter("highway")))
    for way in ways:
        tags = {key: way.tags.get(key) for key in ("highway", "service", "area", "name") if key in way.tags}
        if kind_of(tags) is None:
            continue
        yield tags, [(node.lon, node.lat) for node in way.nodes if node.location.valid()]


def main(arguments):
    as_json = arguments[:1] == ["--json"]
    if as_json:
        arguments = arguments[1:]
    if len(arguments) != 2:
        sys.exit(__doc__.strip())
    source, target = arguments
    if not os.path.isfile(source):
        sys.exit(f"No such file: {source}")
    os.makedirs(os.path.dirname(os.path.abspath(target)), exist_ok=True)
    started = time.monotonic()
    count = write_database(target, from_json(source) if as_json else from_pbf(source), source)
    print(f"{count} roads written to {target} in {time.monotonic() - started:.0f} s "
          f"({os.path.getsize(target) / 1e6:.1f} MB)")


if __name__ == "__main__":
    main(sys.argv[1:])
