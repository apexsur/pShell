// SPDX-License-Identifier: AGPL-3.0-or-later
// pShell's logo: a harpy eagle, harpia, seen from the front. A crest, brows, cheeks and the beak, all folded
// feathers of steel. logo.py draws the same shapes flat.
#define PUT(D, Z, H, R, M) { float c_ = extr((D), p.z - (Z), (H), (R)) * .76; if (c_ < d) { d = c_; m = (M); } }
inline float3 rgb(int c) { float3 v = float3(c >> 16 & 255, c >> 8 & 255, c & 255) / 255.; return pow(v, 2.2); }
// A feather from a to b, pointed at both ends and 2 w wide where it is widest. x is along it, y across.
inline float2 along(float2 p, float2 a, float2 b) { float2 e = normalize(b - a); p -= a; return float2(dot(p, e), dot(p, float2(-e.y, e.x))); }
inline float feather(float2 u, float len, float w) {
    float h = len * .5, R = (h * h + w * w) / (2. * w); u.x -= h; return max(length(u - float2(0, R - w)), length(u + float2(0, R - w))) - R;
}
#define FEATHER(A, B, W, Z, M) { float2 a_ = A, b_ = B, u = along(s, a_, b_); float l = length(b_ - a_); PUT(feather(u, l, W) - .012, (Z) - .36 * abs(u.y) + .05 * u.x, .032, .010, M) }
float solid(float3 p, thread int& m) {
    float2 q = p.xy; float d = extr(sup(q, .975), p.z + .12, .12, .05); m = 40;
    // A little smaller than the tile, and in its middle.
    q = (q - float2(0, -.045)) / .88; float2 s = float2(abs(q.x), q.y);
    FEATHER(float2(.02, -.04), float2(.345, .80), .145, .08, 1)
    FEATHER(float2(-.03, -.58), float2(.56, -.05), .135, .10, 3)
    // The beak: the lower half of one more, folded along the middle, whose top is under the brows.
    { float2 u = float2(.38 - s.y, q.x); PUT(max(feather(u, 1.10, .215) - .010, s.y + .10), .25 - .55 * abs(u.y), .040, .010, 5) }
    FEATHER(float2(-.10, -.15), float2(.78, .34), .160, .32, 2)
    return d;
}
Mat mat(int m, float3 p) {
    Mat M; M.em = 0; M.metal = 1; M.rough = .30; M.alb = 0; M.f0 = rgb(0xcfd5db);
    if (m == 2) M.f0 = rgb(0xb9c2cb);
    if (m == 3) M.f0 = rgb(0x99a3ae);
    if (m == 5) { M.metal = 0; M.rough = .34; M.f0 = .06; M.alb = rgb(0xff9a14); M.em = rgb(0xff9a14) * .20; }
    if (m == 40) { M.metal = 0; M.rough = .40; M.f0 = .05; M.alb = rgb(0x16191d); }
    return M;
}
constant float3 LC = float3(-4.0, 2.7, 3.0), LU = float3(.35, 1.25, 0), LV = float3(.55, 0, .85), LE = float3(1) * 5.6;
float3 env(float3 d) {
    float s = smoothstep(.30, .98, dot(d, normalize(float3(-.70, .55, .45)))), b = smoothstep(.70, .98, dot(d, normalize(float3(.62, .62, .48))));
    return float3(.10 + .06 * d.y + .95 * s + .30 * b) * float3(.95, 1., 1.06);
}
