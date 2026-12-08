//! A fillet whose edges end where their face ends at a wall stops at the wall. The V72 enclosure (asib/
//! papr-enclosure-featurescript, generated/v72_enclosure.fs, feature 87) rounds the top edges of four fabric loop
//! anchors: slotted tabs standing on the case's wall, their sides flared into the wall, so the last arc of each
//! tab's rim arrives tangent to the wall. OCCT's fillet can't end there and failed for all sixty edges. Onshape's
//! fillet ends on the wall: the torus along that arc is cut off by the wall's plane where the ball would roll into
//! the wall.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// A wall 60 x 6 x 30 with a tab standing 20 out of its front at the foot: 20 wide, 8 thick, its far corners rounded 4,
// its sides flared 4 into the wall, a slot 12 x 4 through it. The tab's sketch runs 2 into the wall, so the tab's caps
// keep only their edges outside the wall: three lines and four arcs round the tab from wall to wall, and the slot's
// two lines and two arcs.
function tabOnWall(context is Context)
{
    fCuboid(context, makeId("wall"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(60, 6, 30) * millimeter });
    const sketch = newSketchOnPlane(context, makeId("sketch"), { "sketchPlane" : plane(vector(0, 0, 0) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    const s = 4 * sqrt(0.5);
    skLineSegment(sketch, "root", { "start" : vector(44, 2) * millimeter, "end" : vector(16, 2) * millimeter });
    skLineSegment(sketch, "rootLeft", { "start" : vector(16, 2) * millimeter, "end" : vector(16, 0) * millimeter });
    skArc(sketch, "flareLeft", { "start" : vector(16, 0) * millimeter, "mid" : vector(16 + s, -4 + s) * millimeter, "end" : vector(20, -4) * millimeter });
    skLineSegment(sketch, "left", { "start" : vector(20, -4) * millimeter, "end" : vector(20, -16) * millimeter });
    skArc(sketch, "cornerLeft", { "start" : vector(20, -16) * millimeter, "mid" : vector(24 - s, -16 - s) * millimeter, "end" : vector(24, -20) * millimeter });
    skLineSegment(sketch, "far", { "start" : vector(24, -20) * millimeter, "end" : vector(36, -20) * millimeter });
    skArc(sketch, "cornerRight", { "start" : vector(36, -20) * millimeter, "mid" : vector(36 + s, -16 - s) * millimeter, "end" : vector(40, -16) * millimeter });
    skLineSegment(sketch, "right", { "start" : vector(40, -16) * millimeter, "end" : vector(40, -4) * millimeter });
    skArc(sketch, "flareRight", { "start" : vector(40, -4) * millimeter, "mid" : vector(44 - s, -4 + s) * millimeter, "end" : vector(44, 0) * millimeter });
    skLineSegment(sketch, "rootRight", { "start" : vector(44, 0) * millimeter, "end" : vector(44, 2) * millimeter });
    skLineSegment(sketch, "slotNear", { "start" : vector(26, -13) * millimeter, "end" : vector(34, -13) * millimeter });
    skArc(sketch, "slotRight", { "start" : vector(34, -13) * millimeter, "mid" : vector(36, -11) * millimeter, "end" : vector(34, -9) * millimeter });
    skLineSegment(sketch, "slotFar", { "start" : vector(34, -9) * millimeter, "end" : vector(26, -9) * millimeter });
    skArc(sketch, "slotLeft", { "start" : vector(26, -9) * millimeter, "mid" : vector(24, -11) * millimeter, "end" : vector(26, -13) * millimeter });
    skSolve(sketch);
    extrude(context, makeId("tab"), { "entities" : qSketchRegion(makeId("sketch"), true), "endBound" : BoundingType.BLIND, "depth" : 8 * millimeter,
                "operationType" : NewBodyOperationType.ADD, "defaultScope" : true });
}

// Each solid's volume and how many faces it has.
function measured(context is Context) returns array
{
    var found = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
        found = append(found, [roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 2), size(evaluateQuery(context, qOwnedByBody(b, EntityType.FACE)))]);
    return found;
}

export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    tabOnWall(context);
    const before = measured(context);
    fillet(context, makeId("round"), { "entities" : qCapEntity(makeId("tab"), CapType.END, EntityType.EDGE), "radius" : 1.2 * millimeter });
    return [before, measured(context)];
}
"#;

#[test]
fn a_fillet_stops_at_the_wall_its_face_ends_at() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("fillet_ending_at_wall.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // Before: the wall (10800) and the tab outside it (400 less the slot's 32 + 4π, times 8). The fillet takes
    // 1.2² (1 - π/4) = 0.30903 along 52 of straight edge (16.069); at the two far corners 1.812 each and round the
    // slot's ends 4.404 (the same section turned about each arc's axis); and along each flare 1.642, the part of its
    // quarter turn (2.072) on the tab's side of the wall. 27.38 in all, with a face for each of the eleven edges.
    assert_eq!(found.unwrap(), "[ [ [ 13643.47 , 18 ] ] , [ [ 13616.09 , 29 ] ] ]");
}
