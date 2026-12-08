//! A fillet that narrows to nothing where its two faces come to be tangent ends on the rolling ball's own surface.
//!
//! The PAPR enclosure's case (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs, feature 88a) rounds
//! the roots of its belt anchors with R3. Each anchor stands off a wall and meets it through R4 arcs that are
//! tangent to the wall, and its top edges are rounded R1.2, so along each arc the wall meets a torus, and at the
//! arc's end the two are tangent: the R3 fillet between them narrows to a point there. OCCT fails at that fillet in
//! metres and makes it in millimetres, but ends it with a surface of its own, up to 0.15 mm off the one a 3 mm ball
//! sweeps. Onshape's face is the ball's: 15.4825 mm², where OCCT's had 13.09, and it leaves 4.8398 mm² of the torus
//! where OCCT's left 5.50. The case was 2.8 mm³ under Onshape's over its four such tips.
//!
//! The same shapes here: a wall, an anchor with R4 roots, its top rounded R1.2 along the roots, and the root
//! fillet, at R3 and at other radii. Every number expected is Onshape's, from running this script's operations in
//! a FeatureScript evaluation of a Part Studio (2026-12-08). Areas are compared to 0.0005 mm² and volumes to 0.01
//! mm³ (at R3 Onshape's volume is 6864.916 mm³, the engine's 6864.918 mm³).

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function areas(context is Context, q is Query) returns array
{
    var found = [];
    for (var f in evaluateQuery(context, q))
        found = append(found, roundToPrecision(evArea(context, { "entities" : f }) / millimeter ^ 2, 4));
    return sort(found, function(a, b) { return a - b; });
}

export function probe(radius is number) returns array
{
    var context = newContextWithDefaults(millimeter);
    // The wall: its face at y 0, the body behind it.
    fCuboid(context, makeId("wall"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(60, 5, 20) * millimeter });
    // The anchor, from z 4 to 8: 20 wide and 10 deep, meeting the wall through R4 arcs about (16, -4) and (44, -4).
    const sketch = newSketchOnPlane(context, makeId("outline"), { "sketchPlane" : plane(vector(0, 0, 4) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skArc(sketch, "leftRoot", { "start" : vector(16, 0) * millimeter, "mid" : vector(16 + 4 * sin(45 * degree), -4 + 4 * cos(45 * degree)) * millimeter, "end" : vector(20, -4) * millimeter });
    skLineSegment(sketch, "left", { "start" : vector(20, -4) * millimeter, "end" : vector(20, -10) * millimeter });
    skLineSegment(sketch, "front", { "start" : vector(20, -10) * millimeter, "end" : vector(40, -10) * millimeter });
    skLineSegment(sketch, "right", { "start" : vector(40, -10) * millimeter, "end" : vector(40, -4) * millimeter });
    skArc(sketch, "rightRoot", { "start" : vector(40, -4) * millimeter, "mid" : vector(44 - 4 * sin(45 * degree), -4 + 4 * cos(45 * degree)) * millimeter, "end" : vector(44, 0) * millimeter });
    skLineSegment(sketch, "back", { "start" : vector(44, 0) * millimeter, "end" : vector(16, 0) * millimeter });
    skSolve(sketch);
    opExtrude(context, makeId("anchor"), { "entities" : qSketchRegion(makeId("outline")), "direction" : vector(0, 0, 1), "endBound" : BoundingType.BLIND, "endDepth" : 4 * millimeter });
    opBoolean(context, makeId("join"), { "tools" : qUnion([qCreatedBy(makeId("wall"), EntityType.BODY), qCreatedBy(makeId("anchor"), EntityType.BODY)]), "operationType" : BooleanOperationType.UNION });
    const body = qBodyType(qEverything(EntityType.BODY), BodyType.SOLID);
    // The anchor's top edges along its roots and sides, rounded R1.2: those at z 8 that leave the wall.
    var top = [];
    var roots = [];
    for (var e in evaluateQuery(context, qOwnedByBody(body, EntityType.EDGE)))
    {
        const bounds = evBox3d(context, { "topology" : e, "tight" : true });
        if (abs(bounds.minCorner[2] - 8 * millimeter) > 0.001 * millimeter || abs(bounds.maxCorner[2] - 8 * millimeter) > 0.001 * millimeter)
            continue;
        if (bounds.minCorner[1] < -0.001 * millimeter && bounds.maxCorner[1] < -3 * millimeter + 3.001 * millimeter && bounds.minCorner[1] > -9 * millimeter)
            top = append(top, e);
        if (abs(bounds.minCorner[1]) < 0.001 * millimeter && abs(bounds.maxCorner[1]) < 0.001 * millimeter)
            roots = append(roots, e);
    }
    opFillet(context, makeId("round"), { "entities" : qUnion(top), "radius" : 1.2 * millimeter });
    const torus = qGeometry(qCreatedBy(makeId("round"), EntityType.FACE), GeometryType.TORUS);
    var found = concatenateArrays([[size(top), size(roots)], areas(context, torus)]);
    // The R3 fillet of the root: the edges where the wall's face meets the anchor's top and the two rounds.
    var root = [];
    for (var e in evaluateQuery(context, qOwnedByBody(body, EntityType.EDGE)))
    {
        const bounds = evBox3d(context, { "topology" : e, "tight" : true });
        if (abs(bounds.minCorner[1]) < 0.001 * millimeter && abs(bounds.maxCorner[1]) < 0.001 * millimeter && bounds.minCorner[2] > 6.7 * millimeter && bounds.maxCorner[2] < 8.001 * millimeter && bounds.minCorner[0] > 15 * millimeter && bounds.maxCorner[0] < 45 * millimeter)
            root = append(root, e);
    }
    opFillet(context, makeId("root"), { "entities" : qUnion(root), "radius" : radius * millimeter });
    found = append(found, size(root));
    found = concatenateArrays([found, areas(context, qCreatedBy(makeId("root"), EntityType.FACE)), areas(context, torus)]);
    return append(found, roundToPrecision(evVolume(context, { "entities" : body }) / millimeter ^ 3, 4));
}
"#;

/// What the script finds at a root radius: two top edges rounded and one root edge found; the two rounds' tori;
/// three edges given the root fillet; its two tips and the straight stretch between them; what is left of the tori;
/// and the volume.
fn probe(radius: f64) -> Vec<f64> {
    let found = run_with_large_stack(move || {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("fillet_tip.fs", SOURCE).unwrap();
        engine
            .eval(module, &format!("toString(probe({radius}))"))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap();
    found.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|n| n.parse().ok()).collect()
}

/// Asserts the script's numbers at a radius are Onshape's: the tips, the stretch between, the tori left, the volume.
fn assert_onshape_s(radius: f64, tip: f64, stretch: f64, torus: f64, volume: f64) {
    let found = probe(radius);
    let expected = [2.0, 1.0, 13.1346, 13.1346, 3.0, tip, tip, stretch, torus, torus, volume];
    assert_eq!(found.len(), expected.len(), "at radius {radius}: {found:?}");
    for (k, (got, want)) in found.iter().zip(expected).enumerate() {
        let within = if k + 1 == expected.len() { 0.01 } else { 0.0005 };
        assert!((got - want).abs() <= within, "at radius {radius}: {found:?}, expected {expected:?}");
    }
}

#[test]
fn a_fillet_running_to_a_point_is_the_rolling_ball_s() {
    // At R3, as on the enclosure: the two tips have 15.4825 mm² each.
    assert_onshape_s(3.0, 15.4825, 83.8528, 8.1915, 6864.916);
}

#[test]
fn at_other_radii_too() {
    // (The ball's centres were first looked for along the curve where the two faces' offsets meet, which OCCT
    // finds only loosely near the tip: at 1, 1.5 and 3.5 one tip of the two stayed as OCCT made it, 15.52 mm² for
    // 19.51 mm² at 3.5.) At R0.5, where Onshape's tips have 1.679 mm², OCCT makes no fillet here at all, in metres
    // or millimetres.
    assert_onshape_s(1.0, 3.7801, 30.6388, 11.6231, 6828.08);
    assert_onshape_s(1.5, 6.2262, 44.4868, 10.8749, 6833.885);
    assert_onshape_s(2.0, 8.9809, 57.8053, 10.086, 6841.925);
    assert_onshape_s(3.5, 19.5063, 97.026, 6.8414, 6880.22);
}
