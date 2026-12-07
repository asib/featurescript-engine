//! A chamfer OCCT fails at in metres is tried again in millimetres. The BT30 socket of the V72 enclosure (asib/
//! papr-enclosure-featurescript, generated/bt30_native_socket.fs, N11) chamfers 0.4 mm along the edges where its
//! lofted bore crosses the planes of its entry slots and locking tracks. OCCT's tolerances are fixed in model units
//! and sized for millimetres; in metres, as the engine models, OCCT's chamfer failed along each such edge, and the
//! socket kept its sharp edges: 16.5 mm³ over Onshape's, with 28 faces.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// A 40 x 40 x 20 block with a bore lofted from a circle in its top to an ellipse off the circle's centre 12 below,
// and a slot 4 wide and 8 deep across the bore: the slot's walls and floor cross the lofted face.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("block"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(40, 40, 20) * millimeter });
    const top = newSketchOnPlane(context, makeId("top"), { "sketchPlane" : plane(vector(0, 0, 20) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skCircle(top, "c", { "center" : vector(20, 20) * millimeter, "radius" : 12 * millimeter });
    skSolve(top);
    const low = newSketchOnPlane(context, makeId("low"), { "sketchPlane" : plane(vector(0, 0, 8) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skEllipse(low, "e", { "center" : vector(23, 20) * millimeter, "majorRadius" : 9 * millimeter, "minorRadius" : 6 * millimeter });
    skSolve(low);
    const block = qCreatedBy(makeId("block"), EntityType.BODY);
    loft(context, makeId("bore"), { "sheetProfilesArray" : [{ "sheetProfileEntities" : qSketchRegion(makeId("top")) }, { "sheetProfileEntities" : qSketchRegion(makeId("low")) }],
                "operationType" : NewBodyOperationType.REMOVE, "defaultScope" : false, "booleanScope" : block });
    fCuboid(context, makeId("slot"), { "corner1" : vector(18, -1, 12) * millimeter, "corner2" : vector(22, 41, 21) * millimeter });
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("slot"), EntityType.BODY), "targets" : block, "operationType" : BooleanOperationType.SUBTRACTION });
    // The edge where the slot's wall at x = 18 crosses the bore on the near side.
    var crossing = qNothing();
    for (var e in evaluateQuery(context, qOwnedByBody(block, EntityType.EDGE)))
    {
        const middle = evEdgeTangentLine(context, { "edge" : e, "parameter" : 0.5 }).origin / millimeter;
        if (abs(middle[0] - 18) < 1e-6 && middle[1] < 20 && middle[2] > 12.1 && middle[2] < 19.9)
            crossing = e;
    }
    const before = evVolume(context, { "entities" : block });
    const faces = size(evaluateQuery(context, qOwnedByBody(block, EntityType.FACE)));
    const length = evLength(context, { "entities" : crossing });
    chamfer(context, makeId("ease"), { "entities" : crossing, "width" : 0.4 * millimeter });
    return [roundToPrecision(length / millimeter, 2), roundToPrecision((before - evVolume(context, { "entities" : block })) / millimeter ^ 3, 2),
            size(evaluateQuery(context, qOwnedByBody(block, EntityType.FACE))) - faces];
}
"#;

#[test]
fn a_chamfer_across_a_lofted_face_is_made_in_millimetres() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("chamfer_in_millimetres.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // The edge is 9.18 long. A 0.4 chamfer between faces at a right angle would take 0.08 along it, 0.73; the bore
    // leans from the wall, and the chamfer takes 0.71, with one new face.
    assert_eq!(found.unwrap(), "[ 9.18 , 0.71 , 1 ]");
}
