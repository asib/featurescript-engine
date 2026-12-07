//! A loft between two circles off each other's axes joins the first circle's start to the second circle's point
//! nearest it, as Onshape's does, which twists the loft. The outlet duct of the V72 enclosure (asib/
//! papr-enclosure-featurescript, generated/v72_enclosure.fs, features 63 and 66) has two such lofts, each from a
//! circle to a larger one 3.9 mm off its axis. Onshape's STEP export of the duct has them twisted 15.95° and
//! 24.78°; joined at equal angles, as the engine joined them, they were oblique cones, and the duct came out
//! 43.8 mm³ short.

use fs_interp::run_with_large_stack;

const SOURCE: &str = r#"FeatureScript 3112;
import(path : "onshape/std/geometry.fs", version : "3112.0");

// A solid lofted from a circle about `first` of radius `r1` to one about `second` of radius `r2`, 10 further along
// against the plane's normal: sketched on planes with this normal and x, the centres given in each plane.
function lofted(normal is Vector, x is Vector, first is Vector, r1 is number, second is Vector, r2 is number) returns number
{
    var context = newContextWithDefaults(millimeter);
    var regions = [];
    for (var k, circle in [[first, r1], [second, r2]])
    {
        const id = makeId("sketch" ~ k);
        const sketch = newSketchOnPlane(context, id, { "sketchPlane" : plane(-normal * (10 * k) * millimeter, normal, x) });
        skCircle(sketch, "c", { "center" : circle[0] * millimeter, "radius" : circle[1] * millimeter });
        skSolve(sketch);
        regions = append(regions, { "sheetProfileEntities" : qSketchRegion(id) });
    }
    loft(context, makeId("loft"), { "sheetProfilesArray" : regions });
    return roundToPrecision(evVolume(context, { "entities" : qCreatedBy(makeId("loft"), EntityType.BODY) }) / millimeter ^ 3, 1);
}

export function probe() returns array
{
    const front = vector(0, -1, 0);
    const top = vector(0, 0, 1);
    const x = vector(1, 0, 0);
    return [lofted(front, x, vector(89, 61.5), 9, vector(92, 59), 15.8), lofted(front, x, vector(89, 61.5), 13, vector(92, 59), 17.8),
            lofted(top, x, vector(0, 0), 9, vector(3, -2.5), 15.8), lofted(top, x, vector(0, 0), 9, vector(0, 0), 15.8)];
}
"#;

#[test]
fn circles_off_each_others_axes_are_joined_from_the_first_start() {
    let found = run_with_large_stack(|| {
        let mut engine = fs_geom::engine();
        let module = engine.load_source("offset_circle_loft.fs", SOURCE).unwrap();
        engine
            .eval(module, "toString(probe())")
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .map_err(|e| format!("{e:?}"))
    });
    // A loft 10 long between circles of radius r and R joined a turn of t apart is π 10 (r² + R² + r R cos t) / 3:
    // every section across it is a circle. The duct's two lofts, on planes facing -y as the Front plane does, where
    // a circle starts at its lowest point: 24.78° for radii 9 and 15.8 (4814.5; joined at equal angles 4951.6),
    // 15.95° for 13 and 17.8 (7417.7; 7510.9). On a plane facing +z a circle starts along +x, which gives the same
    // radii 22.62° (4837.0); Onshape's export shows where such circles start, but no loft between them. About one
    // axis there is no twist (4951.6).
    assert_eq!(found.unwrap(), "[ 4814.5 , 7417.7 , 4837 , 4951.6 ]");
}
