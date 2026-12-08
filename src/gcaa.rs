use macroquad::prelude::*;
use serde_json::Value;

pub struct GcaaModel {
    pub mesh: Mesh,
}

impl GcaaModel {
    pub async fn load(name: &str) -> Option<Self> {
        let base = format!("assets/gcaa/guns/{}/", name);
        let geo_path = format!("{}{}.geo.json", base, name);
        let tex_path = format!("{}{}.png", base, name);

        let geo_bytes = load_file(&geo_path).await.ok()?;
        let geo: Value = serde_json::from_slice(&geo_bytes).ok()?;
        let g = geo.get("minecraft:geometry")?.get(0)?;
        let desc = g.get("description")?;
        let tex_w = desc.get("texture_width")?.as_f64()? as f32;
        let tex_h = desc.get("texture_height")?.as_f64()? as f32;

        let texture = load_texture(&tex_path).await.ok()?;

        let bones = g.get("bones")?.as_array()?;

        // Build bone map and children
        let mut bone_map: std::collections::HashMap<String, &Value> =
            std::collections::HashMap::new();
        for b in bones {
            if let Some(n) = b.get("name").and_then(|v| v.as_str()) {
                bone_map.insert(n.to_string(), b);
            }
        }
        let mut children: std::collections::HashMap<Option<String>, Vec<String>> =
            std::collections::HashMap::new();
        for b in bones {
            let name = b
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let parent = b
                .get("parent")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            children.entry(parent).or_default().push(name);
        }

        // Compute world matrices (as 4x4 via nalgebra-less manual). We'll store as (translation, rotation) flattened.
        // Use a simple transform: each bone has pivot + rotation. World = parent * local.
        // Represent transform as a 4x4 matrix stored as [f32;16] (column-major).
        type Mat = [f32; 16];
        fn identity() -> Mat {
            let mut m = [0.0; 16];
            m[0] = 1.0;
            m[5] = 1.0;
            m[10] = 1.0;
            m[15] = 1.0;
            m
        }
        fn mul(a: &Mat, b: &Mat) -> Mat {
            let mut r = [0.0; 16];
            for i in 0..4 {
                for j in 0..4 {
                    let mut s = 0.0;
                    for k in 0..4 {
                        s += a[i + k * 4] * b[k + j * 4];
                    }
                    r[i + j * 4] = s;
                }
            }
            r
        }
        fn translate(t: [f32; 3]) -> Mat {
            let mut m = identity();
            m[12] = t[0];
            m[13] = t[1];
            m[14] = t[2];
            m
        }
        fn rotate_xyz(rx: f32, ry: f32, rz: f32) -> Mat {
            // ZXY order: Rz * Rx * Ry? Bedrock applies Z, X, Y.
            // We'll do: rotate Z, then X, then Y (intrinsic) => matrix = Ry * Rx * Rz
            let (sx, cx) = (rx.sin(), rx.cos());
            let (sy, cy) = (ry.sin(), ry.cos());
            let (sz, cz) = (rz.sin(), rz.cos());
            // Rz
            let rz_m = [
                cz, sz, 0.0, 0.0, -sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            ];
            // Rx
            let rx_m = [
                1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0,
            ];
            // Ry
            let ry_m = [
                cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0,
            ];
            // Ry * Rx * Rz
            let t = mul(&rx_m, &rz_m);
            mul(&ry_m, &t)
        }

        let mut world: std::collections::HashMap<String, Mat> = std::collections::HashMap::new();
        fn compute(
            name: &str,
            parent: Option<Mat>,
            bone_map: &std::collections::HashMap<String, &Value>,
            children: &std::collections::HashMap<Option<String>, Vec<String>>,
            world: &mut std::collections::HashMap<String, Mat>,
        ) {
            let b = match bone_map.get(name) {
                Some(b) => *b,
                None => return,
            };
            let pivot = b
                .get("pivot")
                .and_then(|v| v.as_array())
                .map(|a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                    ]
                })
                .unwrap_or([0.0, 0.0, 0.0]);
            let rot = b
                .get("rotation")
                .and_then(|v| v.as_array())
                .map(|a| {
                    [
                        a[0].as_f64().unwrap_or(0.0) as f32,
                        a[1].as_f64().unwrap_or(0.0) as f32,
                        a[2].as_f64().unwrap_or(0.0) as f32,
                    ]
                })
                .unwrap_or([0.0, 0.0, 0.0]);
            // local = T(pivot) * R * T(-pivot)
            let t_neg = translate([-pivot[0], -pivot[1], -pivot[2]]);
            let r = rotate_xyz(
                rot[0].to_radians(),
                rot[1].to_radians(),
                rot[2].to_radians(),
            );
            let t_pos = translate(pivot);
            let local = mul(&t_pos, &mul(&r, &t_neg));
            let w = match parent {
                Some(p) => mul(&p, &local),
                None => local,
            };
            world.insert(name.to_string(), w);
            if let Some(kids) = children.get(&Some(name.to_string())) {
                for k in kids {
                    compute(k, Some(w), bone_map, children, world);
                }
            }
        }
        // root bones have parent None
        if let Some(roots) = children.get(&None) {
            for r in roots {
                compute(r, None, &bone_map, &children, &mut world);
            }
        }

        // Transform point by matrix
        fn transform_point(m: &Mat, p: [f32; 3]) -> [f32; 3] {
            let x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
            let y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
            let z = m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14];
            [x, y, z]
        }

        fn rotate_point(p: [f32; 3], rot: [f32; 3], pivot: [f32; 3]) -> [f32; 3] {
            let rx = rot[0].to_radians();
            let ry = rot[1].to_radians();
            let rz = rot[2].to_radians();
            let mut x = p[0] - pivot[0];
            let mut y = p[1] - pivot[1];
            let mut z = p[2] - pivot[2];
            // Z
            {
                let (c, s) = (rz.cos(), rz.sin());
                let (nx, ny) = (x * c - y * s, x * s + y * c);
                x = nx;
                y = ny;
            }
            // X
            {
                let (c, s) = (rx.cos(), rx.sin());
                let (ny, nz) = (y * c - z * s, y * s + z * c);
                y = ny;
                z = nz;
            }
            // Y
            {
                let (c, s) = (ry.cos(), ry.sin());
                let (nx, nz) = (x * c + z * s, -x * s + z * c);
                x = nx;
                z = nz;
            }
            [x + pivot[0], y + pivot[1], z + pivot[2]]
        }

        // Build geometry
        let mut positions: Vec<f32> = Vec::new();
        let mut uvs: Vec<f32> = Vec::new();
        let mut normals: Vec<f32> = Vec::new();
        let mut indices: Vec<u16> = Vec::new();

        // Face corner indices (into 8 corners)
        let face_defs: [(&str, [usize; 4], [f32; 3]); 6] = [
            ("north", [1, 0, 3, 2], [0.0, 0.0, -1.0]),
            ("south", [4, 5, 6, 7], [0.0, 0.0, 1.0]),
            ("east", [5, 1, 2, 6], [1.0, 0.0, 0.0]),
            ("west", [0, 4, 7, 3], [-1.0, 0.0, 0.0]),
            ("up", [3, 7, 6, 2], [0.0, 1.0, 0.0]),
            ("down", [0, 1, 5, 4], [0.0, -1.0, 0.0]),
        ];

        for bone in bones {
            let bone_name = bone.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let bw = match world.get(bone_name) {
                Some(m) => *m,
                None => identity(),
            };
            let cubes = match bone.get("cubes").and_then(|v| v.as_array()) {
                Some(c) => c,
                None => continue,
            };
            for cube in cubes {
                let origin = cube
                    .get("origin")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        [
                            a[0].as_f64().unwrap_or(0.0) as f32,
                            a[1].as_f64().unwrap_or(0.0) as f32,
                            a[2].as_f64().unwrap_or(0.0) as f32,
                        ]
                    })
                    .unwrap_or([0.0, 0.0, 0.0]);
                let size = cube
                    .get("size")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        [
                            a[0].as_f64().unwrap_or(0.0) as f32,
                            a[1].as_f64().unwrap_or(0.0) as f32,
                            a[2].as_f64().unwrap_or(0.0) as f32,
                        ]
                    })
                    .unwrap_or([1.0, 1.0, 1.0]);
                let pivot = cube
                    .get("pivot")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        [
                            a[0].as_f64().unwrap_or(0.0) as f32,
                            a[1].as_f64().unwrap_or(0.0) as f32,
                            a[2].as_f64().unwrap_or(0.0) as f32,
                        ]
                    })
                    .unwrap_or([
                        origin[0] + size[0] / 2.0,
                        origin[1] + size[1] / 2.0,
                        origin[2] + size[2] / 2.0,
                    ]);
                let rot = cube
                    .get("rotation")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        [
                            a[0].as_f64().unwrap_or(0.0) as f32,
                            a[1].as_f64().unwrap_or(0.0) as f32,
                            a[2].as_f64().unwrap_or(0.0) as f32,
                        ]
                    })
                    .unwrap_or([0.0, 0.0, 0.0]);
                let uv = cube.get("uv");

                // 8 corners
                let ox = origin[0];
                let oy = origin[1];
                let oz = origin[2];
                let sx = size[0];
                let sy = size[1];
                let sz = size[2];
                let corners: [[f32; 3]; 8] = [
                    [ox, oy, oz],
                    [ox + sx, oy, oz],
                    [ox + sx, oy + sy, oz],
                    [ox, oy + sy, oz],
                    [ox, oy, oz + sz],
                    [ox + sx, oy, oz + sz],
                    [ox + sx, oy + sy, oz + sz],
                    [ox, oy + sy, oz + sz],
                ];
                // apply cube rotation then bone world
                let mut wcorners: Vec<[f32; 3]> = Vec::with_capacity(8);
                for c in &corners {
                    let rc = rotate_point(*c, rot, pivot);
                    wcorners.push(transform_point(&bw, rc));
                }

                let face_uv = |name: &str| -> Option<([f32; 2], [f32; 2])> {
                    let u = uv?.get(name)?;
                    let uv_arr = u.get("uv")?.as_array()?;
                    let uvs = u.get("uv_size")?.as_array()?;
                    let u0 = uv_arr[0].as_f64()? as f32;
                    let v0 = uv_arr[1].as_f64()? as f32;
                    let w = uvs[0].as_f64()? as f32;
                    let h = uvs[1].as_f64()? as f32;
                    Some(([u0, v0], [w, h]))
                };

                for (fname, ci, dir) in &face_defs {
                    let (uv0, uv_size) = match face_uv(fname) {
                        Some(x) => x,
                        None => continue,
                    };
                    let [u, v] = uv0;
                    let [w, h] = uv_size;
                    let i0 = ci[0];
                    let i1 = ci[1];
                    let i2 = ci[2];
                    let i3 = ci[3];
                    let p0 = wcorners[i0];
                    let p1 = wcorners[i1];
                    let p2 = wcorners[i2];
                    let p3 = wcorners[i3];

                    // UV coords
                    let mut u0n = u / tex_w;
                    let mut u1n = (u + w) / tex_w;
                    let mut v0n = v / tex_h;
                    let mut v1n = (v + h) / tex_h;
                    if w < 0.0 {
                        std::mem::swap(&mut u0n, &mut u1n);
                    }
                    if h < 0.0 {
                        std::mem::swap(&mut v0n, &mut v1n);
                    }
                    // flip v for three.js (v up)
                    let uv0 = [u0n, 1.0 - v0n];
                    let uv1 = [u1n, 1.0 - v0n];
                    let uv2 = [u1n, 1.0 - v1n];
                    let uv3 = [u0n, 1.0 - v1n];

                    let base = positions.len() / 3;
                    // ensure u16 fits
                    if base + 4 > u16::MAX as usize {
                        break;
                    }
                    positions.extend_from_slice(&[
                        p0[0], p0[1], p0[2], p1[0], p1[1], p1[2], p2[0], p2[1], p2[2], p3[0],
                        p3[1], p3[2],
                    ]);
                    for _ in 0..4 {
                        normals.extend_from_slice(dir);
                    }
                    uvs.extend_from_slice(&[
                        uv0[0], uv0[1], uv1[0], uv1[1], uv2[0], uv2[1], uv3[0], uv3[1],
                    ]);
                    indices.push(base as u16);
                    indices.push((base + 1) as u16);
                    indices.push((base + 2) as u16);
                    indices.push(base as u16);
                    indices.push((base + 2) as u16);
                    indices.push((base + 3) as u16);
                }
            }
        }

        // Build vertices
        let mut vertices: Vec<Vertex> = Vec::with_capacity(positions.len() / 3);
        for i in 0..(positions.len() / 3) {
            vertices.push(Vertex {
                position: vec3(positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]),
                uv: vec2(uvs[i * 2], uvs[i * 2 + 1]),
                color: WHITE.into(),
                normal: vec4(normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2], 0.0),
            });
        }

        let mesh = Mesh {
            vertices,
            indices,
            texture: Some(texture),
        };

        Some(GcaaModel { mesh })
    }
}
