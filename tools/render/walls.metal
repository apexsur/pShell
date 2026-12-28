// SPDX-License-Identifier: AGPL-3.0-or-later
// The wallpapers: reliefs seen from above, as the icons are. SCENE says which. A tall picture shows -0.8 to 0.8
// across and -1.6 to 1.6 up, a wide one the other way around: what matters is in the middle of both.
#define PUT(D, Z, H, R, M) { float c_ = extr((D), p.z - (Z), (H), (R)); if (c_ < d) { d = c_; m = (M); } }
inline float hash(float2 p) { float3 q = fract(float3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
inline float noise(float2 p) {
    float2 i = floor(p), f = fract(p); f = f * f * f * (f * (f * 6. - 15.) + 10.);
    return mix(mix(hash(i), hash(i + float2(1, 0)), f.x), mix(hash(i + float2(0, 1)), hash(i + 1.), f.x), f.y);
}
inline float step_(float x) { return smoothstep(0., .5, x); }
inline float3 rgb(int c) { float3 v = float3(c >> 16 & 255, c >> 8 & 255, c & 255) / 255.; return pow(v, 2.2); }

#if SCENE == 1 // plumes
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = p.z + .30; m = 100;
    for (int i = 0; i < 11; i++) {
        float2 t = ro(q - float2(1.35, -2.05), 88. + 8.4 * i); float w = .30 * smoothstep(-.3, 1.5, t.x) * (1. - .25 * smoothstep(2., 3.6, t.x));
        float s = seg(t, float2(.2, 0), float2(3.05 - .05 * i, 0)) - w, z = -.20 + .062 * (10 - i) + .30 * t.y - .05 * exp(-abs(t.y) * 26.);
        float c = extr(s, p.z - z, .020, .012) * .78; if (c < d) { d = c; m = i; }
        c = extr(seg(t, float2(.2, 0), float2(2.9, 0)) - .012, p.z - z - .012, .018, .012) * .8; if (c < d) { d = c; m = i; }
    }
    return d;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 1; M.rough = .36; M.alb = 0; M.f0 = mix(rgb(0x5a6673), rgb(0x9aa7b4), float(m % 3) * .3);
    if (m == 100) { M.metal = 0; M.alb = rgb(0x14171b); M.f0 = .04; }
    if (m == 4) M.f0 = rgb(0xf3a024);
    return M;
}
#elif SCENE == 2 || SCENE == 3 // cordillera, at night and by day
float ridge(float x, float s) {
    float h = 0., a = 1.; for (int i = 0; i < 4; i++) { h += a * abs(fract(x * .55 + s) - .5) * 2.; x = x * 2.13 + 7.7 * s; s += .37; a *= .40; } return h;
}
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = p.z + .06; m = 100;
    PUT(length(q - float2(.20, .47)) - .235, -.02, .05, .03, 50)
    for (int i = 0; i < 7; i++) {
        float h = .34 - .27 * i + (.44 - .015 * i) * (ridge(q.x * (.92 - .06 * i) + 3.1 * i, .173 * i + .21) - .72);
        PUT((q.y - h) * .60, .02 + .075 * i, .055, .010, i)
    }
    return d;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .5; M.f0 = .04; float t = float(m) / 6.;
#if SCENE == 2
    M.alb = mix(rgb(0x76889b), rgb(0x171b20), pow(t, .62)); if (m == 100) M.alb = rgb(0x2a333d) * (1. + .3 * p.y);
    if (m == 50) M.alb = rgb(0xffa21f);
#else
    M.alb = mix(rgb(0xc9dff2), rgb(0x1f7f63), pow(t, .8)); if (m == 100) M.alb = mix(rgb(0xf7ead9), rgb(0xa9cdf0), smoothstep(-.1, 1.5, p.y));
    if (m == 50) M.alb = rgb(0xffb52e);
#endif
    return M;
}
#elif SCENE == 4 // sur
constant float3 STARS[5] = {float3(.02, -.70, .165), float3(-.47, .02, .150), float3(.10, .62, .140), float3(.47, .20, .105), float3(.255, -.115, .060)};
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = p.z; m = 100;
    for (int i = 0; i < 5; i++) {
        float2 c = STARS[i].xy; float r = STARS[i].z, l = length(q - c);
        // Each lies in a bowl of its own.
        d = smx(d, -(length(p - float3(c, r * 1.05)) - r * 1.42), .05); float b = length(p - float3(c, r * .62)) - r; if (b < d) { d = b; m = i; }
        d = max(d, -(abs(l - r * 2.2) - .004 + max(p.z + .012, 0.) * 9.) * .1);
    }
    float2 g = floor(q * 5.) , f = q * 5. - g; float2 o = float2(hash(g), hash(g + 17.)) * .7 + .15; float k = hash(g + 5.);
    if (k > .55) { bool far = true; for (int i = 0; i < 5; i++) far = far && length((g + o) / 5. - STARS[i].xy) > STARS[i].z * 2.4; float r = .005 + .012 * hash(g + 9.); if (far) { float b = length(p - float3((g + o) / 5., 0)) - r; if (b < d) { d = b; m = 50; } } }
    return d * .8;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 1; M.rough = .16; M.alb = 0; M.f0 = rgb(0xc9d3dd);
    if (m == 2) M.f0 = rgb(0xffa52a);
    if (m == 50) M.rough = .3;
    if (m == 100) { M.metal = 0; M.rough = .42; M.f0 = .05; M.alb = rgb(0x1f252c); }
    return M;
}
#elif SCENE == 5 // lentes
#define GLASS
#define IOR 1.52
#define FROST .035
#define BOUNCES 12
float solid(float3 p, thread int& m) {
    float2 t = ro(p.xy, 28.); m = 1; float h = .085 * sin(t.x * 9. + .7 * sin(t.y * 1.7)); return (p.z + .80 - h) * .78;
}
float glass(float3 p) {
    float2 q = p.xy; // Lenses: where two balls meet, with a round edge.
    float a = smx(length(p - float3(-.18, .30, -.72)) - .98, length(p - float3(-.18, .30, .88)) - .98, .06), b = smx(length(p - float3(.36, -.34, -.12)) - .66, length(p - float3(.36, -.34, .92)) - .66, .06);
    float c = extr(rb(ro(q - float2(-.34, -.72), 28.), float2(0), float2(.44, .17), .169), p.z - .12, .12, .115); return min(min(a, b), c);
}
float3 tint(float3 p) { return float3(.90, .96, 1.); }
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .45; M.f0 = .04; float2 t = ro(p.xy, 28.); float v = t.x * .42 + .5 + .06 * sin(t.y * 1.7);
    float3 a = rgb(0x1a49e8), b = rgb(0x28b6e8), c = rgb(0xffb02e), e = rgb(0xf0502c);
    M.alb = v < .34 ? mix(a * .55, a, saturate(v / .34)) : v < .56 ? mix(a, b, (v - .34) / .22) : v < .74 ? mix(b, c, smoothstep(.56, .74, v)) : mix(c, e, saturate((v - .74) / .3));
    return M;
}
#elif SCENE == 6 // mosaico
constant int TONES[12] = {0x2f5cf0, 0xee5a30, 0x1fa65f, 0xf5ab2c, 0xdc2f3c, 0x7cc9a6, 0xece6da, 0xa9b6c3, 0x2f5cf0, 0xf08c1e, 0x1fa06d, 0xe8ecf0};
float solid(float3 p, thread int& m) {
    float d = p.z + .22; m = 100; float2 q = ro(p.xy, 0.) / .40, g = round(q);
    for (int y = -1; y < 2; y++) for (int x = -1; x < 2; x++) {
        float2 c = g + float2(x, y); float h = hash(c + 3.), k = hash(c + 41.), up = -.10 + .20 * h * h;
        float e = extr(sup((q - c) * .40, .182), p.z - up, .11, .022) * .9; if (e < d) { d = e; m = k > .70 ? 200 + int(hash(c + 77.) * 11.99) : 110 + int(h * 9.9); }
    }
    return d;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .36; M.f0 = .05; M.alb = rgb(0x1b1f24) * (1. + .10 * float(m - 110)); if (m == 100) M.alb = rgb(0x0c0e11);
    if (m >= 200) M.alb = rgb(TONES[m - 200]);
    return M;
}
#elif SCENE == 7 // dunas
float high(float2 q) {
    float2 w = q + .16 * float2(noise(q * 1.1), noise(q * 1.1 + 9.)); float v = dot(w, normalize(float2(.42, 1.))) * 2.15 + .55 * noise(q * .8 + 4.); float f = fract(v);
    float s = f < .72 ? smoothstep(0., .72, f) : 1. - smoothstep(.72, 1., f); s = f < .72 ? f / .72 : 1. - (f - .72) / .28; s = s * s * (3. - 2. * s) * .5 + s * .5;
    return .26 * s;
}
float solid(float3 p, thread int& m) { m = 1; return (p.z - high(p.xy)) * .50; }
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .6; M.f0 = .03; M.alb = mix(rgb(0xe9c9a4), rgb(0xf6e8d6), saturate(p.y * .4 + .5)); return M;
}
#elif SCENE == 8 // curvas
float field2(float2 q) { return .62 * noise(q * 1.05 + 2.3) + .28 * noise(q * 2.1 + 11.) + .10 * noise(q * 4. + 5.); }
float solid(float3 p, thread int& m) {
    float d = p.z + .30; m = 100; float n = field2(p.xy); float2 e = float2(.004, 0); float g = length(float2(field2(p.xy + e.xy) - n, field2(p.xy + e.yx) - n)) / .004; g = max(g, .35);
    for (int i = 0; i < 9; i++) { float s = clamp((.30 + .055 * i - n) / g, -.12, .12); PUT(s * .8, -.24 + .058 * i, .030, .009, i) }
    return d * .85;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .45; M.f0 = .045; float t = m == 100 ? 0. : float(m + 1) / 9.; float3 a = rgb(0x0a1d33), b = rgb(0x1d5f8f), c = rgb(0x7fd0d8);
    M.alb = t < .6 ? mix(a, b, t / .6) : mix(b, c, (t - .6) / .4); if (m == 8) M.alb = rgb(0xffb02e); return M;
}
#elif SCENE == 9 // sol
float solid(float3 p, thread int& m) {
    float2 q = p.xy - float2(0, .12); float l = length(q), d = p.z + .62; m = 100;
    for (int i = 0; i < 9; i++) { float r = .23 + .165 * i + .012 * i * i, z = -.52 + .068 * i; float c = extr(r - l, p.z - z + .5, .5, .016); if (c < d) { d = c; m = 100; } }
    float b = length(p - float3(0, .12, -.40)) - .165; if (b < d) { d = b; m = 50; }
    return d;
}
Mat mat(int m, float3 p) { Mat M; M.em = 0; M.metal = 0; M.rough = .5; M.f0 = .04; M.alb = rgb(0xdfe5eb); if (m == 50) { M.alb = rgb(0xffa01c); M.rough = .28; } return M; }
#elif SCENE == 10 // marea
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = p.z + .10; m = 100;
    PUT(length(q - float2(-.16, .56)) - .27, -.05, .05, .03, 50)
    for (int i = 0; i < 9; i++) {
        float a = .115 - .006 * i, h = .50 - .255 * i + a * sin(q.x * (2.1 + .13 * i) + 1.9 * i) + .035 * sin(q.x * 5.3 + 2.7 * i);
        PUT((q.y - h) * .86, .02 + .068 * i, .060, .016, i)
    }
    return d * .92;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .42; M.f0 = .045; float t = float(m) / 8.;
    float3 a = rgb(0xffc48a), b = rgb(0xf0705a), c = rgb(0x8a3f7d), e = rgb(0x1d2350);
    M.alb = t < .3 ? mix(a, b, t / .3) : t < .62 ? mix(b, c, (t - .3) / .32) : mix(c, e, (t - .62) / .38);
    if (m == 100) M.alb = mix(rgb(0xffdcae), rgb(0xf2a7a0), smoothstep(.3, 1.6, p.y));
    if (m == 50) M.alb = rgb(0xfff0cf);
    return M;
}
#elif SCENE == 11 // hojas
// Where each leaf begins, and the cosine and sine of where it points: a sunflower's spiral, from outside in.
constant float4 LEAVES[46] = {
    {2.0230, 0.8003, -0.9397, -0.3420}, {-1.9674, 0.8858, 0.9988, 0.0498}, {0.8900, -2.0747, 0.1527, 0.9883}, {0.6261, 2.1585, 0.0378, -0.9993},
    {-1.7824, -1.1185, 0.7925, 0.6098}, {1.9856, -0.4785, -0.7400, 0.6726}, {-1.1524, 1.7889, 0.9211, -0.3894}, {-0.2590, -2.1382, 0.3501, 0.9367},
    {1.5006, 1.3686, -0.9046, -0.4262}, {-1.9314, 0.0917, 0.8645, 0.5027}, {1.3487, -1.4660, -0.2795, 0.9602}, {-0.0820, 2.0426, 0.1419, -0.9899},
    {-1.1919, -1.5440, 0.3218, 0.9468}, {1.8116, 0.2592, -0.8953, 0.4454}, {-1.4743, 1.1221, 0.9817, -0.1906}, {0.3835, -1.8803, -0.2496, 0.9683},
    {0.8718, 1.6412, -0.8350, -0.5503}, {-1.6353, -0.5605, 0.6292, 0.7773}, {1.5275, -0.7742, -0.7309, 0.6825}, {-0.6336, 1.6625, 0.2254, -0.9743},
    {-0.5558, -1.6600, -0.1850, 0.9827}, {1.4141, 0.8001, -0.9977, 0.0678}, {-1.5094, 0.4396, 0.9978, -0.0669}, {0.8223, -1.4030, -0.7548, 0.6559},
    {0.2600, 1.6030, -0.6841, -0.7294}, {-1.1613, -0.9686, 0.4197, 0.9076}, {1.4240, -0.1354, -0.9884, 0.1517}, {-0.9418, 1.1172, 0.3384, -0.9410},
    {-0.0000, -1.4760, -0.5592, 0.8290}, {0.8922, 1.0584, -0.9069, -0.4213}, {-1.2775, -0.1215, 0.9998, 0.0192}, {0.9861, -0.8224, -0.9857, 0.1687},
    {-0.2088, 1.2868, -0.3927, -0.9197}, {-0.6232, -1.0634, 0.2781, 0.9606}, {1.0781, 0.3140, -0.8962, -0.4436}, {-0.9496, 0.5373, 0.5157, -0.8568},
    {0.3499, -1.0449, -0.7725, 0.6350}, {0.3724, 0.9772, -0.5269, -0.8499}, {-0.8342, -0.4228, 0.9929, 0.1185}, {0.8246, -0.2826, -0.9611, -0.2763},
    {-0.4024, 0.7577, 0.0610, -0.9981}, {-0.1602, -0.7857, 0.1861, 0.9825}, {0.5486, 0.4175, -0.5130, -0.8584}, {-0.5856, 0.0838, 0.7497, -0.6618},
    {0.3209, -0.4156, -0.8754, 0.4835}, {0.0169, 0.4199, 0.0582, -0.9983},
};
float solid(float3 p, thread int& m) {
    float d = p.z + .34; m = 100;
    for (int i = 0; i < 46; i++) {
        float4 at = LEAVES[i]; float2 o = p.xy - at.xy, t = float2(at.z * o.x + at.w * o.y, -at.w * o.x + at.z * o.y); float l = 1.12 - .010 * i, x = clamp(t.x / l, 0., 1.);
        if ((length(t - float2(l * .5, 0)) - l * .62) * .5 > d) continue;
        float w = l * .30 * pow(max(sin(3.14159 * pow(x, .78)), 0.), .85), s = max((abs(t.y) - w) * .72, max(-t.x, t.x - l));
        // A rib in the middle, veins to both sides, and the whole leaf is bent.
        float v = abs(fract((t.x - abs(t.y) * .75) * 8.5) - .5) / 8.5;
        float z = -.28 + .015 * i + .15 * x * (1. - x) + .16 * abs(t.y) - .016 * exp(-abs(t.y) * 70.) - .007 * exp(-v * 150.) * smoothstep(.0, .03, w - abs(t.y));
        float e = extr(s, p.z - z, .012, .009) * .80; if (e < d) { d = e; m = i; }
    }
    return d * .9;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .38; M.f0 = .05; float t = float(m) / 45.;
    M.alb = mix(rgb(0x0b3b33), rgb(0x3f9a5c), t * .60 + .40 * hash(float2(m, 3))); if (m == 100) M.alb = rgb(0x07201e);
    if (m == 40) M.alb = rgb(0xf0a62c); if (m == 33 || m == 24) M.alb = rgb(0x86c06a);
    return M;
}
#elif SCENE == 12 // dalia
float solid(float3 p, thread int& m) {
    float2 q = p.xy - float2(0, .10); float d = p.z + .42, l = length(q), at = atan2(q.y, q.x) * 57.29578; m = 100;
    for (int j = 0; j < 11; j++) {
        int n = 21 - j; float step = 360. / n, turn = step * .5 * (j % 2) + 3. * j, out = 1.78 * pow(.80, float(j)), len = out * .52;
        if (max(l - out, out - 2.1 * len - l) * .5 > d) continue;
        float k = round((at - turn) / step);
        for (int i = -1; i < 2; i++) {
            float2 t = ro(q, (k + i) * step + turn); float x = (t.x - out + len) / len, w = out * 3.14159 / n * 1.12;
            float s = (length(float2((t.x - out + len) / len, t.y / w)) - 1.) * w * .62;
            // Each is a spoon: its tip and its sides come up.
            float z = -.36 + .052 * j + .16 * out * x * x * step_(x) + .55 * t.y * t.y / w - .010 * exp(-abs(t.y) / w * 14.);
            float e = extr(s, p.z - z, .010, .008) * .62; if (e < d) { d = e; m = j; }
        }
    }
    float b = length(p - float3(0, .10, .10)) - .125; if (b < d) { d = b; m = 50; }
    return d * .9;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .46; M.f0 = .04; float t = float(m) / 10.;
    float3 a = rgb(0x5a1846), b = rgb(0xe0446a), c = rgb(0xffb48a); M.alb = t < .55 ? mix(a, b, t / .55) : mix(b, c, (t - .55) / .45);
    if (m == 100) M.alb = rgb(0x2a0f28); if (m == 50) M.alb = rgb(0xffb52e);
    return M;
}
#elif SCENE == 13 // arcos
constant int PAINT[6] = {0xf2ebdf, 0x23406b, 0xe2603a, 0xf0ad35, 0x2f8f83, 0xefc7b5};
float solid(float3 p, thread int& m) {
    float d = p.z + .16; m = 100; float2 q = p.xy / .40 + .5, g = floor(q);
    for (int y = -1; y < 2; y++) for (int x = -1; x < 2; x++) {
        float2 c = g + float2(x, y), f = (q - c) * .40; float h = hash(c + 11.), k = hash(c + 29.); int base = int(h * 5.99), next = (base + 1 + int(k * 4.99)) % 6, last = (next + 1 + int(hash(c + 7.) * 3.99)) % 6;
        if (last == base) last = (last + 1) % 6;
        float2 u = abs(f - .20) - .194; float sq = max(u.x, u.y); float e = extr(sq, p.z + .08, .075, .010); if (e < d) { d = e; m = base; }
        float turn = hash(c + 53.); float2 o = float2(turn < .5 ? 0. : .40, fract(turn * 2.) < .5 ? 0. : .40); float r = length(f - o);
        if (k < .82) {
            e = extr(max(r - .372, sq + .004), p.z + .01, .050, .010); if (e < d) { d = e; m = next; }
            e = extr(max(r - .245, sq + .004), p.z - .06, .050, .010); if (e < d) { d = e; m = last; }
            e = extr(max(r - .118, sq + .004), p.z - .13, .050, .010); if (e < d) { d = e; m = base; }
        } else { e = length(float3(f - .20, p.z + .01)) - .125; if (e < d) { d = e; m = next; } }
    }
    return d * .9;
}
Mat mat(int m, float3 p) { Mat M; M.em = 0; M.metal = 0; M.rough = .42; M.f0 = .045; M.alb = m == 100 ? rgb(0x15181d) : rgb(PAINT[m]); return M; }
#elif SCENE == 14 // luna
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = p.z + .30; m = 100;
    float3 c = float3(.10, .46, -.10), r = p - c; float b = length(r) - .46;
    if (b < .2) for (int i = 0; i < 16; i++) {
        float a = 2.39996 * i, z = 1. - (i + .5) / 17., k = .05 + .13 * hash(float2(i, 2.)); float3 n = float3(sqrt(1. - z * z) * float2(cos(a), sin(a)), z) * (.46 + k * .62);
        b = smx(b, k - length(r - n), .022);
    }
    if (b < d) { d = b; m = 50; }
    for (int i = 0; i < 6; i++) {
        // A bank of cloud: a wavy edge with round heads on it, large and small.
        float y = .02 - .30 * i + .09 * sin(q.x * (1.5 + .2 * i) + 2.1 * i), s = (q.y - y + .06) * .9;
        for (int k = 0; k < 2; k++) {
            float w = k ? .23 : .47, x = q.x + .37 * i + .13 * k, g = round(x / w);
            for (int j = -1; j < 2; j++) { float h = hash(float2(g + j, i * 2 + k + 3.)); s = smn(s, length(float2(x - (g + j + .5 * (h - .5)) * w, q.y - y + .06 - .06 * h)) - w * (.30 + .34 * h), .035); }
        }
        PUT(s, .06 + .085 * i, .060, .040, i)
    }
    float2 v = floor(q * 6.), f = q * 6. - v, o = float2(hash(v), hash(v + 17.)) * .7 + .15; float2 at = (v + o) / 6.;
    if (hash(v + 5.) > .50 && length(at - c.xy) > .60) { float e = length(p - float3(at, -.29)) - .004 - .012 * hash(v + 9.) ; if (e < d) { d = e; m = 51; } }
    return d * .8;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 0; M.rough = .5; M.f0 = .04; float t = float(m) / 5.;
    M.alb = mix(rgb(0x8f9fd6), rgb(0x242c5c), pow(t, .7)); if (m == 100) M.alb = mix(rgb(0x2b3570), rgb(0x10142e), smoothstep(-.2, 1.5, p.y));
    if (m == 50) M.alb = rgb(0xffe3b0); if (m == 51) { M.alb = rgb(0xfff2d8); M.em = .5; }
    return M;
}
#endif

#if SCENE == 7 // a low sun
constant float3 LC = float3(-3.4, 6.0, 2.3), LU = float3(.5, .28, 0), LV = float3(0, .2, .5), LE = float3(1., .82, .60) * 80.;
#else
constant float3 LC = float3(-4.0, 2.7, 3.0), LU = float3(.35, 1.25, 0), LV = float3(.55, 0, .85), LE = float3(1) * 5.6;
#endif
float3 env(float3 d) {
#if SCENE == 7
    return float3(.24, .235, .27) * (1.1 + .4 * d.y);
#endif
    float s = smoothstep(.30, .98, dot(d, normalize(float3(-.70, .55, .45)))), b = smoothstep(.70, .98, dot(d, normalize(float3(.62, .62, .48))));
    return float3(.10 + .06 * d.y + .85 * s + .14 * b) * float3(.95, 1., 1.06);
}
