// The MMD plugin's deformer: spherical deform (SDEF), which keeps an
// elbow or a knee from thinning as it bends by turning a vertex about a
// centre between its two bones instead of blending their matrices.
//
// Stream 0 is the vertex's centre C, with 1 in `w` for an SDEF vertex and
// 0 for one that blends as usual; streams 1 and 2 are the points the two
// bones carry for it (worked out from C, R0, and R1 when the model is
// read, as MikuMikuDance does).

// The turn of a rotation matrix, as a quaternion.
fn turn_of(m: mat3x3<f32>) -> vec4<f32> {
    let trace = m[0][0] + m[1][1] + m[2][2];
    if trace > 0.0 {
        let s = sqrt(trace + 1.0) * 2.0;
        return vec4<f32>((m[1][2] - m[2][1]) / s, (m[2][0] - m[0][2]) / s, (m[0][1] - m[1][0]) / s, 0.25 * s);
    }
    if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
        let s = sqrt(1.0 + m[0][0] - m[1][1] - m[2][2]) * 2.0;
        return vec4<f32>(0.25 * s, (m[1][0] + m[0][1]) / s, (m[2][0] + m[0][2]) / s, (m[1][2] - m[2][1]) / s);
    }
    if m[1][1] > m[2][2] {
        let s = sqrt(1.0 + m[1][1] - m[0][0] - m[2][2]) * 2.0;
        return vec4<f32>((m[1][0] + m[0][1]) / s, 0.25 * s, (m[2][1] + m[1][2]) / s, (m[2][0] - m[0][2]) / s);
    }
    let s = sqrt(1.0 + m[2][2] - m[0][0] - m[1][1]) * 2.0;
    return vec4<f32>((m[2][0] + m[0][2]) / s, (m[2][1] + m[1][2]) / s, 0.25 * s, (m[0][1] - m[1][0]) / s);
}

// `v` turned by the quaternion `q`.
fn turned(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

fn deform(vertex: DeformVertex) -> Deformed {
    if vertex.streams[0].w == 0.0 {
        return linear_blend(vertex);
    }
    let m0 = joint_matrix(vertex.joints.x);
    let m1 = joint_matrix(vertex.joints.y);
    let w0 = vertex.weights.x;
    let w1 = vertex.weights.y;
    let q0 = turn_of(mat3x3<f32>(m0[0].xyz, m0[1].xyz, m0[2].xyz));
    var q1 = turn_of(mat3x3<f32>(m1[0].xyz, m1[1].xyz, m1[2].xyz));
    // The shorter way round.
    if dot(q0, q1) < 0.0 {
        q1 = -q1;
    }
    let blended = q0 * w0 + q1 * w1;
    let q = blended / max(length(blended), 1e-6);
    let centre = vertex.streams[0].xyz;
    let carried = (m0 * vec4<f32>(vertex.streams[1].xyz, 1.0)).xyz * w0
        + (m1 * vec4<f32>(vertex.streams[2].xyz, 1.0)).xyz * w1;
    return Deformed(
        turned(q, vertex.position - centre) + carried,
        turned(q, vertex.normal),
        turned(q, vertex.tangent.xyz),
    );
}
