// The MMD plugin's material: MikuMikuDance's own shading, as
// MikuMikuEffect's `full.fx` writes it out, in the values the model was
// painted for (the model's `colorOutput` is `encoded`: nothing here is
// linear light).
//
// Slot 0 is the material's texture, slot 1 its sphere map, slot 2 its
// toon ramp; an empty slot samples white. Attribute stream 0 is the
// vertex's additional UV 1, which a sub-texture sphere map is read with.

struct Params {
    // The diffuse colour, and the material's alpha.
    diffuse: vec4f,
    // The ambient colour; `w`: the sphere mode (0 none, 1 multiply, 2 add,
    // 3 a sub-texture, multiplied).
    ambient: vec4f,
    // The specular colour; `w`: its power, 0 for none.
    specular: vec4f,
    // `x`: 1 with a toon ramp, else 0.
    flags: vec4f,
};

fn material_fragment(fragment: Fragment) -> vec4f {
    // A face seen from behind is lit as its back.
    let normal = fragment.normal * select(-1.0, 1.0, fragment.front_facing);
    // Without a light, MikuMikuDance's own, from above and before the
    // model.
    let lit = frame.light_count > 0u;
    let to_light = select(normalize(vec3f(0.5, 1.0, 0.5)), frame.lights[0].to_light.xyz, lit);
    let light = select(vec3f(154.0 / 255.0), frame.lights[0].color.rgb, lit);

    var color = clamp(params.diffuse.rgb * light + params.ambient.rgb, vec3f(0.0), vec3f(1.0));
    let texture = textureSample(texture_0, sampler_0, fragment.uv);
    color *= texture.rgb;

    // The sphere map is looked up by where the normal points on screen.
    let seen = (frame.view * vec4f(normal, 0.0)).xy;
    let mode = params.ambient.w;
    let sphere_uv = select(seen * vec2f(0.5, -0.5) + 0.5, fragment.attributes[0].xy, mode == 3.0);
    let sphere = textureSample(texture_1, sampler_1, sphere_uv).rgb;
    color = select(color, color * sphere, mode == 1.0 || mode == 3.0);
    color = select(color, color + sphere, mode == 2.0);

    // The toon ramp, from its bottom (facing the light) to its top.
    let facing = dot(normal, to_light);
    let toon = textureSample(texture_2, sampler_2, vec2f(0.0, 0.5 - 0.5 * facing)).rgb;
    color = select(color, color * toon, params.flags.x == 1.0);

    let half_way = safe_normalize(to_light + fragment.view);
    let shine = pow(max(dot(normal, half_way), 0.0), max(params.specular.w, 1e-3));
    color += select(vec3f(0.0), shine * params.specular.rgb * light, params.specular.w > 0.0);

    return vec4f(color, params.diffuse.a * texture.a);
}
