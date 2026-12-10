// The MMD plugin's material: MikuMikuDance's own shading, as
// MikuMikuEffect's `full.fx` writes it out, in the values the model was
// painted for (the model's `colorOutput` is `encoded`: nothing here is
// linear light).
//
// Slot 0 is the material's texture, slot 1 its sphere map, slot 2 its
// toon ramp; an empty slot samples white. Attribute stream 0 is the
// vertex's additional UV 1, which a sub-texture sphere map is read with;
// stream 1's `x` is the vertex's edge scale.

struct Params {
    // The diffuse colour, and the material's alpha.
    diffuse: vec4f,
    // The ambient colour; `w`: the sphere mode (0 none, 1 multiply, 2 add,
    // 3 a sub-texture, multiplied).
    ambient: vec4f,
    // The specular colour; `w`: its power, 0 for none.
    specular: vec4f,
    // `x`: 1 with a toon ramp, else 0. `y`: the edge's size.
    flags: vec4f,
    // The edge's colour and alpha.
    edge: vec4f,
    // What material morphs do to the colour of the texture, of the sphere
    // map, and of the toon ramp: what multiplies it, and what is added.
    texture_factor: vec4f,
    texture_sum: vec4f,
    sphere_factor: vec4f,
    sphere_sum: vec4f,
    toon_factor: vec4f,
    toon_sum: vec4f,
};

// `color` as material morphs change it: `full.fx` shows the changed colour
// by the sum of the two alphas, over `none`, the colour that does nothing.
fn tinted(color: vec3f, factor: vec4f, sum: vec4f, none: vec3f) -> vec3f {
    return mix(none, color * factor.rgb + sum.rgb, factor.a + sum.a);
}

// The canvas height an edge of size 1 is one pixel wide at: an edge keeps
// its width on screen at any distance and grows with the canvas. Measured
// against MikuMikuDance's own renders at 3840 by 2160, where its edges are
// wide enough to measure; at 1920 by 1080 they are too thin to tell this
// from widths half again as large or small.
const EDGE_HEIGHT: f32 = 810.0;

// The edge: the model's back faces, pushed out along where each vertex's
// normal points on screen by the edge's size, so that they show around the
// front faces as an outline of even width.
fn material_outline_vertex(vertex: Vertex) -> VertexOffset {
    let seen = (frame.view * vec4f(vertex.normal, 0.0)).xy;
    let along = seen / max(length(seen), 1e-6);
    let width = 2.0 * params.flags.y * vertex.attributes[1].x / EDGE_HEIGHT;
    let offset = along * width * vec2f(frame.height_over_width, 1.0) * vertex.clip.w;
    return VertexOffset(vec3f(0.0), offset);
}

fn material_outline_fragment(fragment: Fragment) -> vec4f {
    return vec4f(params.edge.rgb, params.edge.a * params.diffuse.a);
}

// A light's colour as the model's painted values: a frame's lights are in
// linear light, whoever gives them.
fn painted(linear: vec3f) -> vec3f {
    let value = clamp(linear, vec3f(0.0), vec3f(1.0));
    let low = value * 12.92;
    let high = 1.055 * pow(value, vec3f(1.0 / 2.4)) - 0.055;
    return select(high, low, value <= vec3f(0.0031308));
}

// Towards the light: without one, MikuMikuDance's own, from above and
// before the model.
fn towards_light() -> vec3f {
    return select(normalize(vec3f(0.5, 1.0, 0.5)), frame.lights[0].to_light.xyz, frame.light_count > 0u);
}

// The light's colour, as painted values.
fn light_color() -> vec3f {
    return select(vec3f(154.0 / 255.0), painted(frame.lights[0].color.rgb), frame.light_count > 0u);
}

// MikuMikuDance shades at the vertices and interpolates: where a sphere
// map is read, how far the surface faces the light, and the specular
// highlight. A model's normals may turn sharply between two vertices
// (down the middle of a face), and each of these worked out at a pixel
// from the renormalised normal would draw a line there that
// MikuMikuDance does not. A back face is shaded as its front is.
//
// `[0].xy`: where the sphere map is read, by where the normal points on
// screen. `[0].z`: the normal's dot with the way to the light. `[1].rgb`:
// the specular highlight.
fn material_varyings(vertex: Vertex) -> array<vec4f, 4> {
    let seen = (frame.view * vec4f(vertex.normal, 0.0)).xy;
    let to_light = towards_light();
    let view = select(
        safe_normalize(frame.forward.xyz),
        safe_normalize(frame.eye.xyz - vertex.position),
        frame.eye.w == 1.0,
    );
    let half_way = safe_normalize(to_light + view);
    // `full.fx` has no test of the power: at 0 the whole specular colour
    // is added everywhere, as `pow(x, 0)` is 1.
    let shine = pow(max(dot(vertex.normal, half_way), 0.0), max(params.specular.w, 0.0));
    return array<vec4f, 4>(
        vec4f(seen * vec2f(0.5, -0.5) + 0.5, dot(vertex.normal, to_light), 0.0),
        vec4f(shine * params.specular.rgb * light_color(), 0.0),
        vec4f(0.0),
        vec4f(0.0),
    );
}

fn material_fragment(fragment: Fragment) -> vec4f {
    let light = light_color();

    let white = vec3f(1.0);
    let painted_texture = textureSample(texture_0, sampler_0, fragment.uv);
    let texture = vec4f(
        tinted(painted_texture.rgb, params.texture_factor, params.texture_sum, white),
        painted_texture.a,
    );
    let mode = params.ambient.w;
    let sphere_uv = select(fragment.varyings[0].xy, fragment.attributes[0].xy, mode == 3.0);
    // A sphere map that is added does nothing at black, else at white.
    let painted_sphere = textureSample(texture_1, sampler_1, sphere_uv);
    let sphere = tinted(
        painted_sphere.rgb,
        params.sphere_factor,
        params.sphere_sum,
        select(white, vec3f(0.0), mode == 2.0),
    );
    // The toon ramp, from its top (facing the light) to its bottom, and
    // its darkest colour.
    let facing = fragment.varyings[0].z;
    let toon = tinted(
        textureSample(texture_2, sampler_2, vec2f(0.0, 0.5 - 0.5 * facing)).rgb,
        params.toon_factor,
        params.toon_sum,
        white,
    );
    let toon_dark = tinted(
        textureSample(texture_2, sampler_2, vec2f(0.0, 1.0)).rgb,
        params.toon_factor,
        params.toon_sum,
        white,
    );
    let has_toon = params.flags.x == 1.0;

    // MikuMikuDance lights a surface by its ramp alone: the colour before
    // the ramp is the same wherever the light is.
    let base = clamp(params.diffuse.rgb * light + params.ambient.rgb, vec3f(0.0), vec3f(1.0));
    var lit = base * texture.rgb;
    lit = select(lit, lit * sphere, mode == 1.0 || mode == 3.0);
    lit = select(lit, lit + sphere, mode == 2.0);

    let specular = fragment.varyings[1].rgb;

    // Without a shadow map the toon ramp shades the surface. With one,
    // as MikuMikuDance's self-shadow does: the lit colour where the light
    // reaches, that colour times the ramp's darkest where it does not,
    // and a short ramp of its own where the surface turns away.
    let ramped = select(lit, lit * toon, has_toon) + specular;
    // A surface without a ramp has no turning away to shade.
    let seen_by_light = shadow_visibility(fragment.position);
    let reached = select(seen_by_light, min(clamp(facing * 3.0, 0.0, 1.0), seen_by_light), has_toon);
    // With self-shadow MikuMikuDance works the highlight out at each
    // pixel, as `full.fx`'s self-shadow pass does.
    let half_way = safe_normalize(towards_light() + fragment.view);
    let shine = pow(max(dot(fragment.normal, half_way), 0.0), max(params.specular.w, 0.0));
    let highlight = shine * params.specular.rgb * light;
    let shadowed = mix(select(lit, lit * toon_dark, has_toon), lit + highlight, reached);
    let color = select(ramped, shadowed, shadow_exists());

    // A sphere map's alpha is the surface's too, as `full.fx` has it.
    let sphere_alpha = select(painted_sphere.a, 1.0, mode == 0.0);
    return vec4f(color, params.diffuse.a * texture.a * sphere_alpha);
}
