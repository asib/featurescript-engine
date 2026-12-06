//! A compressed query's `SWEPT_BODY`: the bodies an extrude made, as a merge scope names a body an earlier extrude
//! made. The V72 enclosure (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs) trims its case with an
//! extrude whose scope is the body its first extrude swept; without this query that cut failed, and the case kept
//! its first outline (214 × 132 mm where Onshape's is 192 × 132). Its PF09 deletes four of the twelve inserts one
//! extrude made, named by the sketch circles they were extruded from, after all twelve have been moved; picked by
//! where they lie, none touched its circle, and all twelve went.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// One extrude of two squares apart: two bodies. The swept body query finds both; narrowed by the edges of one
// square (ORIGINAL_DEPENDENCY), it finds that one. A cut scoped to it leaves the other whole. Each is still found by
// its own square's edge once square b's body has been moved away and square a's body put where b's was.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    const sketch = newSketchOnPlane(context, makeId("sketch"), { "sketchPlane" : plane(vector(0, 0, 0) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skRectangle(sketch, "a", { "firstCorner" : vector(0, 0) * millimeter, "secondCorner" : vector(10, 10) * millimeter });
    skRectangle(sketch, "b", { "firstCorner" : vector(20, 0) * millimeter, "secondCorner" : vector(30, 10) * millimeter });
    skSolve(sketch);
    extrude(context, makeId("ext"), { "entities" : qSketchRegion(makeId("sketch")), "endBound" : BoundingType.BLIND, "depth" : 5 * millimeter });
    const swept = { "queryType" : "SWEPT_BODY", "historyType" : "CREATION", "entityType" : EntityType.BODY,
                "operationId" : makeId("ext") + "opExtrude" } as Query;
    const sweptB = { "queryType" : "SWEPT_BODY", "historyType" : "CREATION", "entityType" : EntityType.BODY,
                "operationId" : makeId("ext") + "opExtrude",
                "disambiguationData" : [{ "disambiguationType" : "ORIGINAL_DEPENDENCY",
                        "originals" : [sketchEntityQuery(makeId("sketch") + "wireOp", EntityType.EDGE, "b.left")] }] } as Query;
    const sweptA = { "queryType" : "SWEPT_BODY", "historyType" : "CREATION", "entityType" : EntityType.BODY,
                "operationId" : makeId("ext") + "opExtrude",
                "disambiguationData" : [{ "disambiguationType" : "ORIGINAL_DEPENDENCY",
                        "originals" : [sketchEntityQuery(makeId("sketch") + "wireOp", EntityType.EDGE, "a.left")] }] } as Query;
    const both = size(evaluateQuery(context, swept));
    const foundB = evaluateQuery(context, sweptB);
    const centreB = size(foundB) == 1 ? evBox3d(context, { "topology" : foundB[0] }) : undefined;
    // A cut along the edge of both squares, scoped to the swept body of square b.
    fCuboid(context, makeId("tool"), { "corner1" : vector(-1, -1, -1) * millimeter, "corner2" : vector(31, 2, 6) * millimeter });
    opBoolean(context, makeId("cut"), { "tools" : qCreatedBy(makeId("tool"), EntityType.BODY), "targets" : sweptB,
                "operationType" : BooleanOperationType.SUBTRACTION });
    var volumes = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
        volumes = append(volumes, roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 3));
    opTransform(context, makeId("moveB"), { "bodies" : sweptB, "transform" : transform(vector(0, 50, 0) * millimeter) });
    opTransform(context, makeId("moveA"), { "bodies" : sweptA, "transform" : transform(vector(20, 0, 0) * millimeter) });
    var moved = [];
    for (var b in evaluateQuery(context, sweptB))
    {
        const bounds = evBox3d(context, { "topology" : b });
        moved = append(moved, [roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 3),
                    roundToPrecision((bounds.minCorner[1] + bounds.maxCorner[1]) / 2 / millimeter, 3)]);
    }
    return [both, size(foundB),
            centreB == undefined ? -1 : roundToPrecision((centreB.minCorner[0] + centreB.maxCorner[0]) / 2 / millimeter, 3),
            sort(volumes, function(x, y) { return x - y; }), moved];
}
"#;

#[test]
fn swept_body_finds_the_bodies_an_extrude_made() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("swept_body.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // Both bodies; square b alone, centred at x = 25; then a whole (500) and b less a 10 x 2 x 5 strip (400); and
    // moved, b's body alone again (400), now centred at y = 56.
    assert_eq!(found.unwrap(), "[ 2 , 1 , 25 , [ 400 , 500 ] , [ [ 400 , 56 ] ] ]");
}
