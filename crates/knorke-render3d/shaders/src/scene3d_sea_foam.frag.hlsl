// The pattern of foam, drawn once: a tile that repeats. r: the net old foam tears into, 1 on its strings; g: bubbles;
// b: soft patches; a: a finer net, also the light the waves gather on the ground.
static const float kSize = 512.0;

float2 Point(int2 c, int n, uint seed)
{
    uint2 u = uint2((c % n + n) % n);
    uint h = (u.x * 1597334677u) ^ (u.y * 3812015801u) ^ (seed * 2798796415u);
    h = h * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28) + 4u)) ^ h) * 277803737u;
    h = (h >> 22) ^ h;
    return float2(h & 0xffffu, h >> 16) / 65536.0;
}

// Distances to the nearest and the second nearest of the points of n x n cells.
float2 Cells(float2 uv, int n, uint seed)
{
    float2 p = uv * float(n);
    int2 c = int2(floor(p));
    float2 d = 9.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            int2 at = c + int2(x, y);
            float l = length(float2(at) + Point(at, n, seed) - p);
            d = l < d.x ? float2(l, d.x) : float2(d.x, min(d.y, l));
        }
    }
    return d;
}

float Soft(float2 uv, int n, uint seed)
{
    float2 p = uv * float(n);
    int2 c = int2(floor(p));
    float2 f = p - floor(p);
    f = f * f * (3.0 - 2.0 * f);
    return lerp(lerp(Point(c, n, seed).x, Point(c + int2(1, 0), n, seed).x, f.x),
                lerp(Point(c + int2(0, 1), n, seed).x, Point(c + int2(1, 1), n, seed).x, f.x), f.y);
}

float Net(float2 uv, int n, uint seed)
{
    float2 d = Cells(uv, n, seed);
    return 1.0 - smoothstep(0.0, 0.42, d.y - d.x);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    float2 uv = position.xy / kSize;
    float2 bent = uv + 0.03 * (float2(Soft(uv, 9, 1u), Soft(uv, 9, 2u)) - 0.5)
        + 0.012 * (float2(Soft(uv, 31, 3u), Soft(uv, 31, 4u)) - 0.5);
    float net = max(Net(bent, 7, 5u), 0.75 * Net(bent, 17, 6u));
    float2 b = Cells(uv, 48, 7u);
    float bubbles = saturate(1.0 - 1.4 * b.x) * 0.6 + 0.4 * saturate(1.0 - 1.4 * Cells(uv, 97, 8u).x);
    float soft = 0.55 * Soft(uv, 5, 9u) + 0.3 * Soft(uv, 13, 10u) + 0.15 * Soft(uv, 37, 11u);
    return float4(net, bubbles, soft, Net(bent, 11, 12u));
}
