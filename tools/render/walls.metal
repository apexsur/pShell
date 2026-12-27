// SPDX-License-Identifier: AGPL-3.0-or-later
// The wallpapers: reliefs seen from above, as the icons are. SCENE says which. A tall picture shows -0.8 to 0.8
// across and -1.6 to 1.6 up, a wide one the other way around: what matters is in the middle of both.
#define PUT(D, Z, H, R, M) { float c_ = extr((D), p.z - (Z), (H), (R)); if (c_ < d) { d = c_; m = (M); } }
inline float hash(float2 p) { float3 q = fract(float3(p.xyx) * .1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
inline float noise(float2 p) {
    float2 i = floor(p), f = fract(p); f = f * f * f * (f * (f * 6. - 15.) + 10.);
    return mix(mix(hash(i), hash(i + float2(1, 0)), f.x), mix(hash(i + float2(0, 1)), hash(i + 1.), f.x), f.y);
}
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
