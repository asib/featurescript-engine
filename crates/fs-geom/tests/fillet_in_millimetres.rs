//! A fillet OCCT fails at in metres is tried again in millimetres. The V72 enclosure (asib/
//! papr-enclosure-featurescript, generated/v72_enclosure.fs, feature 88a) rounds the roots of two fabric loop anchors
//! R3: the edge where a tab's top meets the wall the tab stands on, carried on along the edges tangent to it. Those
//! run down each side where the R1.2 fillet round the tab's rim meets the wall, a torus and a plane that end up
//! tangent, so the root fillet narrows to nothing at each end. OCCT's tolerances are fixed in model units and sized
//! for millimetres; in metres, as the engine models, OCCT's fillet failed there, and the fillet fell back to a
//! straight piece along the top edge alone, with flat ends. In millimetres OCCT makes the fillet with its tapering
//! ends, the faces Onshape makes; each end is then given the rolling ball's surface, which OCCT's isn't
//! (`fillet_tip.rs`). The numbers expected are Onshape's, from running this script's operations in a FeatureScript
//! evaluation of a Part Studio (2026-12-08).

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
    fillet(context, makeId("round"), { "entities" : qCapEntity(makeId("tab"), CapType.END, EntityType.EDGE), "radius" : 1.2 * millimeter });
    const before = measured(context);
    fillet(context, makeId("root"), { "entities" : qContainsPoint(qEverything(EntityType.EDGE), vector(30, 0, 8) * millimeter),
                "radius" : 3 * millimeter, "tangentPropagation" : true });
    return [before, measured(context)];
}
"#;

#[test]
fn a_fillet_narrowing_to_nothing_is_made_in_millimetres() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("fillet_in_millimetres.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // Three faces more: the fillet's cylinder along the top edge, and a face tapering to a point at each end. The
    // cylinder runs between the points where the ball's foot on the tab's top reaches the rim's fillet, 17.794 apart,
    // and adds 9 (1 - π/4) = 1.9314 along that length (34.37). Each tapering end adds 3.61, to 41.59 in all; as
    // OCCT made the ends, narrower than the ball's, each added 2.92. Without the retry the fillet was the straight
    // piece along the whole top edge, flat at both ends: 13657.33 with 34 faces.
    assert_eq!(found.unwrap(), "[ [ [ 13616.09 , 29 ] ] , [ [ 13657.68 , 32 ] ] ]");
}
