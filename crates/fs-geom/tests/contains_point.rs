//! `qContainsPoint` finds a solid body by a point inside it, not only by a point on its boundary. Part Studios pick
//! bodies that way, and Onshape builds them: the PAPR enclosure (asib/papr-enclosure-featurescript) finds its case
//! wall, its socket and each reference spade by a point inside them.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

function found(context is Context, p is Vector) returns number
{
    return size(evaluateQuery(context, qContainsPoint(qBodyType(qEverything(EntityType.BODY), BodyType.SOLID), p * millimeter)));
}

// How many solids hold each point: inside a cube off its centre, at its centre, outside it, and inside a thin
// slab (a 6.18 x 0.7 mm spade blade, 11 mm long).
export function probe() returns array
{
    var context = newContextWithDefaults(millimeter);
    fCuboid(context, makeId("cube"), { "corner1" : vector(0, 0, 0) * millimeter, "corner2" : vector(10, 10, 10) * millimeter });
    fCuboid(context, makeId("blade"), { "corner1" : vector(146.91, -20.3, 36.4) * millimeter, "corner2" : vector(153.09, -9.3, 37.1) * millimeter });
    return [found(context, vector(1, 2, 3)), found(context, vector(5, 5, 5)), found(context, vector(11, 5, 5)),
            found(context, vector(150, -10.3, 36.75)), found(context, vector(147, -20, 36.5))];
}
"#;

#[test]
fn contains_point_finds_a_solid_by_a_point_inside_it() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("contains_point.fs", SOURCE).unwrap();
        engine.eval(module, "toString(probe())").map(|v| v.as_str().unwrap_or_default().to_string()).map_err(|e| format!("{e:?}"))
    });
    assert_eq!(found.unwrap(), "[ 1 , 1 , 0 , 1 , 1 ]");
}
