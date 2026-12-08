//! A circle in several edges is one circle to a loft, as Onshape has it.
//!
//! Onshape lofts a circle drawn as four arcs as the circle: the loft has one edge there, and is the loft a circle
//! drawn whole gives. Here four arcs were a smooth profile of four edges. A loft from them to a circle off their
//! axis joined them at equal angles, an oblique cone, where two circles are joined from the first's start to the
//! second's nearest point, which twists the loft (4565.78 mm³ for 4503.95 mm³ below).
//!
//! The same holds at a loft's end. The PAPR enclosure's outlet duct (asib/papr-enclosure-featurescript,
//! generated/v72_enclosure.fs, "Q10 - Tangent passage through outlet flange") lofts a passage to the start of a
//! bore and matches the bore's tangency there. The bore's slope changes round its start circle (-8.1° to +1.9°),
//! and the engine has that bore in four faces, so the circle is four edges where Onshape has one. A profile of
//! several edges takes its end derivative from each vertex's value to the next: the passage followed the bore only
//! at the four joins, and came out up to 0.035 mm narrower than Onshape's between them. A profile whose edges run
//! on into each other is now the one closed curve it is, and the duct's passage lies within 0.001 mm of Onshape's
//! STEP export all round. No small shape here leaves a bore in four faces, so that half rests on the duct.
//!
//! Below, a bore starts from a circle drawn as four arcs, or drawn whole, and a passage is matched to it. Onshape,
//! asked in a FeatureScript evaluation of a Part Studio (2026-12-08), gives the same either way: the bore 4503.834
//! mm³ and 1750.769 mm², one edge at its start; the passage 1662.759 mm³ (from arcs) and 1662.756 mm³, 929.556
//! mm². The engine's bore has the ruled volume, 4503.95 mm³, 0.003% over Onshape's figure, and its passage is 0.1%
//! over (its rule for how far a matched end's derivative reaches is fitted, not Onshape's own).

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function onPlane(context is Context, id is Id, z is number) returns Sketch
{
    return newSketchOnPlane(context, id, { "sketchPlane" : plane(vector(0, 0, z) * millimeter, vector(0, 0, 1), vector(1, 0, 0)) });
}

function measure(context is Context, q is Query) returns array
{
    return [roundToPrecision(evVolume(context, { "entities" : q }) / millimeter ^ 3, 2),
        roundToPrecision(evArea(context, { "entities" : qOwnedByBody(q, EntityType.FACE) }) / millimeter ^ 2, 2)];
}

// The bore's volume and area, the passage's, and how many edges the bore's start has.
export function probe(arcs is boolean) returns array
{
    var context = newContextWithDefaults(millimeter);
    const id = makeId("loft");
    // The bore: from radius 10 at z 12, about (20, 20), to radius 14 at z 22, 3 mm further along y, so its slope
    // changes round its start.
    const rim = onPlane(context, id + "a", 12);
    if (arcs)
    {
        const r = 10;
        const h = r * sqrt(0.5);
        const corners = [vector(20 + r, 20), vector(20, 20 + r), vector(20 - r, 20), vector(20, 20 - r)];
        const mids = [vector(20 + h, 20 + h), vector(20 - h, 20 + h), vector(20 - h, 20 - h), vector(20 + h, 20 - h)];
        for (var i = 0; i < 4; i += 1)
            skArc(rim, "arc" ~ i, { "start" : corners[i] * millimeter, "mid" : mids[i] * millimeter, "end" : corners[(i + 1) % 4] * millimeter });
    }
    else
        skCircle(rim, "c", { "center" : vector(20, 20) * millimeter, "radius" : 10 * millimeter });
    skSolve(rim);
    const far = onPlane(context, id + "b", 22);
    skCircle(far, "c", { "center" : vector(20, 23) * millimeter, "radius" : 14 * millimeter });
    skSolve(far);
    opLoft(context, id + "bore", { "profileSubqueries" : [qSketchRegion(id + "a"), qSketchRegion(id + "b")], "bodyType" : ToolBodyType.SOLID });
    // The passage: from radius 9 at z 6 to the bore's start face, matching the faces next to that face.
    const near = onPlane(context, id + "c", 6);
    skCircle(near, "c", { "center" : vector(20, 20) * millimeter, "radius" : 9 * millimeter });
    skSolve(near);
    const start = qCapEntity(id + "bore", CapType.START, EntityType.FACE);
    opLoft(context, id + "passage", { "profileSubqueries" : [qSketchRegion(id + "c"), start], "bodyType" : ToolBodyType.SOLID,
                "derivativeInfo" : [{ "profileIndex" : 1, "magnitude" : 1, "matchCurvature" : false, "adjacentFaces" : qAdjacent(start, AdjacencyType.EDGE, EntityType.FACE),
                        "userDefinedAdjacentFaces" : false }] });
    return [measure(context, qCreatedBy(id + "bore", EntityType.BODY)), measure(context, qCreatedBy(id + "passage", EntityType.BODY)),
        size(evaluateQuery(context, qAdjacent(start, AdjacencyType.EDGE, EntityType.EDGE)))];
}
"#;

fn probe(arcs: bool) -> String {
    run_with_large_stack(move || {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("loft_match_split_circle.fs", SOURCE).unwrap();
        engine
            .eval(module, &format!("toString(probe({arcs}))"))
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    })
    .unwrap()
}

#[test]
fn a_circle_in_four_arcs_lofts_as_the_circle() {
    // The bore's volume and area, the passage's, and one edge at the bore's start, the same from four arcs as from
    // the circle.
    let whole = probe(false);
    assert_eq!(whole, "[ [ 4503.95 , 1750.77 ] , [ 1664.51 , 929.61 ] , 1 ]");
    assert_eq!(probe(true), whole);
}
