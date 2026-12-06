//! A compressed query's disambiguation data narrows it wherever it is nested: std's features wrap each of their
//! queries in a qUnion. The V72 enclosure (asib/papr-enclosure-featurescript, generated/v72_enclosure.fs, CC05)
//! cuts its blower carrier down to a disc with the sketch region between a square and a circle, picked from the
//! sketch's regions by the edges round it; with that data ignored inside the qUnion the cut took both regions, and
//! the whole carrier with them.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// The edge of a sketch's regions drawn by one sketch entity, as Onshape's compressed queries name it.
function imprint(sketchId is Id, entity is string) returns Query
{
    return { "queryType" : "IMPRINT", "historyType" : "CREATION", "entityType" : EntityType.EDGE, "operationId" : sketchId + "imprint",
            "derivedFrom" : sketchEntityQuery(sketchId + "wireOp", EntityType.EDGE, entity) } as Query;
}

// A square with a circle in it: two regions. The one between them has the square's sides on its left and the circle
// on its right. A plate under both, cut through with that region, is left as a disc.
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("plate"), { "corner1" : vector(1, 1, 5) * millimeter, "corner2" : vector(19, 19, 7) * millimeter });
    const sketchId = makeId("sketch");
    const sketch = newSketchOnPlane(context, sketchId, { "sketchPlane" : plane(vector(0, 0, 0) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
    skLineSegment(sketch, "a", { "start" : vector(0, 0) * millimeter, "end" : vector(20, 0) * millimeter });
    skLineSegment(sketch, "b", { "start" : vector(20, 0) * millimeter, "end" : vector(20, 20) * millimeter });
    skLineSegment(sketch, "c", { "start" : vector(20, 20) * millimeter, "end" : vector(0, 20) * millimeter });
    skLineSegment(sketch, "d", { "start" : vector(0, 20) * millimeter, "end" : vector(0, 0) * millimeter });
    skCircle(sketch, "e", { "center" : vector(10, 10) * millimeter, "radius" : 5 * millimeter });
    skSolve(sketch);
    const between = { "queryType" : "IMPRINT", "historyType" : "CREATION", "entityType" : EntityType.FACE, "operationId" : sketchId + "imprint",
                "disambiguationData" : [{ "disambiguationType" : "TOPOLOGY",
                        "entities" : [[imprint(sketchId, "a"), 1], [imprint(sketchId, "b"), 1], [imprint(sketchId, "c"), 1],
                            [imprint(sketchId, "d"), 1], [imprint(sketchId, "e"), -1]] }] } as Query;
    var areas = [];
    for (var q in [between, qUnion([between]), qIntersection([between, qEverything(EntityType.FACE)])])
    {
        var found = [];
        for (var f in evaluateQuery(context, q))
            found = append(found, roundToPrecision(evArea(context, { "entities" : f }) / millimeter ^ 2, 3));
        areas = append(areas, found);
    }
    extrude(context, makeId("cut"), { "entities" : qUnion([between]), "endBound" : BoundingType.BLIND, "depth" : 10 * millimeter,
                "operationType" : NewBodyOperationType.REMOVE, "defaultScope" : false, "booleanScope" : qUnion([qCreatedBy(makeId("plate"), EntityType.BODY)]) });
    var volumes = [];
    for (var b in evaluateQuery(context, qBodyType(qEverything(EntityType.BODY), BodyType.SOLID)))
        volumes = append(volumes, roundToPrecision(evVolume(context, { "entities" : b }) / millimeter ^ 3, 3));
    return [areas, volumes];
}
"#;

#[test]
fn a_nested_query_keeps_its_disambiguation() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("disambiguated_subquery.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // The region between the square and the circle (400 - 25π) alone, on its own, in a union and in an
    // intersection; the plate cut to a disc (25π × 2).
    assert_eq!(found.unwrap(), "[ [ [ 321.46 ] , [ 321.46 ] , [ 321.46 ] ] , [ 157.08 ] ]");
}
