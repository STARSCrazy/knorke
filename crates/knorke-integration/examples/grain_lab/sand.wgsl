// A visual-only dry sand bath. One grid cell per diameter, metres, +Z up.
// Each invocation writes only its own body. Cell chains are rebuilt every
// substep. Their order can differ between executions, unlike the CPU solver.
struct Grain {
    position: vec3f,
    next: u32,
    velocity: vec3f,
    hue: f32,
}
struct View {
    camera: vec4f, // cos/sin yaw, cos/sin pitch
    scale: vec4f,  // clip units per metre, radius, centre height
    tool: vec4f,
}
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read_write> state: array<Grain>;
@group(0) @binding(2) var<storage, read_write> trial: array<Grain>;
@group(0) @binding(3) var<storage, read_write> heads: array<atomic<u32>>;
const dt = 1.0 / 240.0;
fn cell(p: vec3f) -> vec3i {
    return clamp(vec3i(floor(p / (2.*view.scale.z))) + vec3i(64,64,1),
                 vec3i(1), vec3i(126,126,94));
}
fn slot(c: vec3i) -> u32 {
    return u32(c.x + 128*(c.y + 128*c.z));
}
@compute @workgroup_size(64)
fn predict(@builtin(global_invocation_id) id: vec3u) {
    let i=id.x;
    var g=state[i];
    g.velocity.z-=9.81*dt;
    g.position+=dt*g.velocity;
    g.next=atomicExchange(&heads[slot(cell(g.position))], i+1u);
    trial[i]=g;
}
fn contact(v: vec3f,n: vec3f,overlap: f32) -> vec3f {
    let slip=v-n*dot(n,v);
    return n*overlap-slip*min(dt,.55*overlap/max(length(slip),.00001));
}
@compute @workgroup_size(64)
fn settle(@builtin(global_invocation_id) id: vec3u) {
    let i=id.x;
    let g=trial[i];
    let r=view.scale.z;
    let c=cell(g.position);
    var delta=vec3f(0.);
    var count=0.;
    for(var z=-1;z<=1;z++){
        for(var y=-1;y<=1;y++){
            for(var x=-1;x<=1;x++){
                var j=atomicLoad(&heads[slot(c+vec3i(x,y,z))]);
                while j!=0u {
                    let k=j-1u;
                    let other=trial[k];
                    j=other.next;
                    let d=g.position-other.position;
                    let l2=dot(d,d);
                    if(k!=i && l2<4.*r*r) {
                        let l=sqrt(max(1.e-12,l2));
                        delta+=contact(g.velocity-other.velocity,d/l,2.*r-l);
                        count+=1.;
                    }
                }
            }
        }
    }
    // Relax simultaneous contact corrections for dense, highly connected piles.
    var p=g.position+delta*min(.18,1.18/max(1.,count));
    if(view.tool.w>0.) {
        let d=p-view.tool.xyz;
        let l=max(length(d),.00001);
        p+=d/l*max(0.,view.tool.w+r-l);
    }
    let bound=1.48-r;
    p=clamp(p,vec3f(-bound,-bound,r),vec3f(bound,bound,175.*r));
    if(p.z<=r) {
        let drift=p.xy-state[i].position.xy;
        let drag=min(1.,.72*max(0.,r-g.position.z)/max(length(drift),1.e-8));
        p=vec3f(p.xy-drift*drag,p.z);
    }
    let v=(p-state[i].position)/dt;
    // Let fast grains travel freely and dissipate residual vibration at rest.
    let attenuation=select(.999,mix(.92,.999,smoothstep(.04,1.5,length(v))),count>0.);
    state[i]=Grain(p,0u,v*min(attenuation,.88*r/(dt*max(.001,length(v)))),g.hue);
}

// A separate read-only binding exposes the same allocation to the vertex stage.
@group(0) @binding(4) var<storage, read> visible: array<Grain>;
fn sampleNoise(seed:u32)->f32 {
    var h=seed*747796405u+2891336453u;
    h=((h>>((h>>28u)+4u))^h)*277803737u;
    return f32((h>>22u)^h)*(1./4294967296.);
}
struct Vertex {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) tint: vec3f,
    @location(2) radius: f32,
}
@vertex
fn sphere(@builtin(vertex_index) v:u32,@builtin(instance_index) i:u32) -> Vertex {
    let corners=array<vec2f,6>(vec2f(-1,-1),vec2f(1,-1),vec2f(-1,1),
                                vec2f(-1,1),vec2f(1,-1),vec2f(1,1));
    var p=view.tool.xyz;
    var r=view.tool.w;
    var tint=vec3f(.11,.68,.71);
    if i<arrayLength(&visible) {
        let g=visible[i];
        // A single simulation point shades a patch of matte sand. Keep all
        // offsets in world space so the grain pattern stays put while orbiting.
        let grain=v/6u;
        let key=i*64u+grain*4u;
        let s=vec3f(sampleNoise(key),sampleNoise(key+1u),sampleNoise(key+2u));
        let noise=sampleNoise(key+3u);
        r=view.scale.z*(.33+.18*noise);
        if arrayLength(&visible)>65536u { r*=1.35; }
        p=g.position+view.scale.z*(s-.5)*vec3f(2.85,2.85,1.67);
        p.z=max(r,p.z);
        tint=mix(vec3f(.63,.39,.17),vec3f(.99,.86,.61),.16*g.hue+.84*noise)*
             (.74+.26*smoothstep(0.,.26,p.z));
    }
    let a=view.camera;
    let x=dot(p.xy,a.xy);
    let y=dot(p.xy,vec2f(-a.y,a.x));
    let z=p.z-view.scale.w;
    let centre=vec2f(x,y*a.w+z*a.z);
    let depth=.5-(z*a.w-y*a.z)*.08;
    let uv=corners[v%6u];
    return Vertex(vec4f((centre+uv*r)*view.scale.xy,depth,1.),uv,tint,r);
}
struct Fragment {
    @builtin(frag_depth) depth:f32,
    @location(0) rgba:vec4f,
}
@fragment
fn shade(v:Vertex)->Fragment {
    let q=dot(v.uv,v.uv);
    if(q>1.){discard;}
    let n=vec3f(v.uv,sqrt(1.-q));
    let diffuse=max(0.,dot(n,normalize(vec3f(-.5,.75,.6))));
    if v.radius<.04 {
        return Fragment(v.clip.z-.08*n.z*v.radius,vec4f(v.tint*(.81+.22*diffuse),1.));
    }
    let spec=pow(max(0.,dot(n,normalize(vec3f(-.23,.4,1.)))),28.);
    return Fragment(v.clip.z-.08*n.z*v.radius,vec4f(v.tint*(.41+.67*diffuse)+.28*spec,1.));
}
