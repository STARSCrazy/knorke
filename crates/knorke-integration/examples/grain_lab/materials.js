// Smooth vertex normals for a woven sheet and the surface of elastic solids.
// All arrays are scratch for the current view, never inputs to the solver.
function materialMesh(gl,program,shared,buffer){
 const shader=program(shared+`
 layout(location=0) in vec3 position;
 layout(location=1) in vec3 normal;
 centroid out vec3 n;
 out vec2 uv;
 void main(){
  n=axes*normal;
  uv=vec2(gl_VertexID%25,gl_VertexID/25)/24.;
  gl_Position=project(position);
 }`,`
 centroid in vec3 n;
 in vec2 uv;
 uniform highp int mode;
 out vec4 color;
 void main(){
  vec3 N=normalize(n);
  if(mode!=6&&N.z<0.)N=-N;
  vec3 L=normalize(vec3(-.46,.78,.62));
  float lit=max(dot(N,L),0.);
  if(mode==4){
   float edge=min(min(uv.x,uv.y),min(1.-uv.x,1.-uv.y));
   float hem=1.-smoothstep(.021,.028,edge);
   float thread=1.-smoothstep(.001,.0035,abs(edge-.016));
   vec2 weave=uv*320.;
   vec2 pattern=cos(weave*6.283)*(1.-smoothstep(vec2(.15),vec2(.65),fwidth(weave)));
   vec3 cotton=mix(vec3(.12,.67,.64),vec3(.07,.38,.38),hem);
   color=vec4((cotton+.15*thread)*(.62+.38*lit+.026*(pattern.x+pattern.y)),1.);
  }else if(mode==6){
   // Broad wet highlights over a continuous matte base, no per-pixel grit.
   vec3 r=reflect(vec3(0.,0.,-1.),N);
   float gleam=pow(max(0.,dot(r,L)),8.);
   float rim=pow(1.-N.z,2.);
   vec3 clay=vec3(.39,.219,.123)*(.54+.56*lit+.08*N.y);
   color=vec4(clay+vec3(.115,.099,.085)*(gleam+.26*rim),1.);
  }else{
   vec3 reflection=reflect(vec3(0.,0.,-1.),N);
   float rim=pow(1.-N.z,2.2);
   float spec=pow(max(0.,dot(L,reflection)),34.);
   float strip=smoothstep(.86,.95,reflection.y)*(.7+.3*reflection.x);
   float glow=clamp(.53-.46*N.y+.35*N.x,0.,1.);
   vec3 hue=mode==8?vec3(.95,.08,.19):vec3(1.,.165,.047);
   vec3 jelly=hue*(.55+.45*lit)+vec3(.29,.145,.041)*glow*glow;
   color=vec4(jelly+vec3(1.,.87,.78)*(.82*spec+.44*strip+.57*rim),1.);
  }
 }`);
 const position=gl.createBuffer(),normal=gl.createBuffer(),element=gl.createBuffer();
 const max=65536,vertices=new Float32Array(max*3),normals=new Float32Array(max*3);
 const faces=new Uint32Array(24*max),avg=new Float32Array(max*4);
 const size=96,field=new Float32Array(size**3),ids=new Uint32Array(size**3);
 const strides=[1,size,size*size];
 const corners=[0,1,size,size+1,size*size,size*size+1,size*size+size,size*size+size+1];
 const density=new Float32Array(8);
 let count,used;
 function quad(a,b,c,d,flip){
  faces[used++]=a;faces[used++]=flip?d:b;faces[used++]=c;
  faces[used++]=c;faces[used++]=flip?b:d;faces[used++]=a;
 }
 function cloth(points){
  count=625;vertices.set(points);
  for(let y=0;y<24;y++)for(let x=0;x<24;x++){
   const k=y*25+x;
   quad(k,k+1,k+26,k+25,false);
  }
 }
 // Surface nets: splat smooth, compact kernels and fit one vertex per
 // boundary cell. The two sides of a tear disconnect as density drops.
 function volume(points,mud){
  let x0=Infinity,y0=Infinity,z0=Infinity,x1=-Infinity,y1=-Infinity,z1=-Infinity;
  for(let i=0;i<points.length;i+=3){
   x0=Math.min(x0,points[i]);x1=Math.max(x1,points[i]);
   y0=Math.min(y0,points[i+1]);y1=Math.max(y1,points[i+1]);
   z0=Math.min(z0,points[i+2]);z1=Math.max(z1,points[i+2]);
  }
  // Keep the sample lattice fixed in world space. A stray drop may change
  // the strides of the packed box, never the spacing of the whole puddle.
  const h=.046;
  const support=mud?.235/h:3.6;
  const cutoff=mud?2.45:1.42;
  const margin=Math.ceil(support)+1;
  x0=Math.floor(x0/h)-margin;y0=Math.floor(y0/h)-margin;z0=Math.floor(z0/h)-margin;
  const nx=Math.ceil(x1/h)-x0+margin,ny=Math.ceil(y1/h)-y0+margin,nz=Math.ceil(z1/h)-z0+margin;
  const row=nx+1,plane=row*(ny+1);
  if(plane*(nz+1)>field.length)return false;
  strides[1]=row;strides[2]=plane;
  for(let i=0;i<8;i++)corners[i]=(i&1)+((i>>1)&1)*row+(i>>2)*plane;
  field.fill(0,0,(nz+1)*plane);
  for(let i=0;i<points.length;i+=3){
   const x=points[i]/h-x0,y=points[i+1]/h-y0,z=points[i+2]/h-z0;
   for(let c=Math.ceil(z-support);c<=z+support;c++){
    const dz=(z-c)*(z-c);
    for(let b=Math.ceil(y-support);b<=y+support;b++){
     const d=dz+(y-b)*(y-b);
     for(let a=Math.ceil(x-support);a<=x+support;a++){
      const f=1.-(d+(x-a)*(x-a))/(support*support);
      if(f>0)field[c*plane+b*row+a]+=f*f*f;
     }
    }
   }
  }
  for(let z=1;z<nz;z++)for(let y=1;y<ny;y++)for(let x=1;x<nx;x++){
   const k=x+y*row+z*plane;
   let mask=0;
   for(let j=0;j<8;j++){
    density[j]=field[k+corners[j]]-cutoff;
    if(density[j]>0)mask|=1<<j;
   }
   if(!mask||mask===255)continue;
   if(count===max||used+18>faces.length)return false;
   let sx=0,sy=0,sz=0,edges=0;
   for(let j=0;j<8;j++)for(let a=1;a<8;a*=2){
    if(j&a||!(((mask>>j)^(mask>>(j+a)))&1))continue;
    const t=density[j]/(density[j]-density[j+a]);
    sx+=a===1?t:j&1;sy+=a===2?t:(j>>1)&1;sz+=a===4?t:j>>2;edges++;
   }
   vertices[3*count]=(x+x0+sx/edges)*h;
   vertices[3*count+1]=(y+y0+sy/edges)*h;
   vertices[3*count+2]=(z+z0+sz/edges)*h;
   ids[k]=count++;
   for(let j=0;j<3;j++){
    if(!((mask^(mask>>(1<<j)))&1))continue;
    const a=strides[(j+1)%3],b=strides[(j+2)%3];
    quad(ids[k],ids[k-a],ids[k-a-b],ids[k-b],!(mask&1));
   }
  }
  // Relax tangles and shallow dimples without connecting disjoint patches.
  for(let pass=0;pass<(mud?6:3);pass++){
   avg.fill(0,0,4*count);
   for(let j=0;j<used;j+=3)for(let k=0;k<3;k++){
    const a=4*faces[j+k],b=3*faces[j+(k+1)%3];
    avg[a]+=vertices[b];avg[a+1]+=vertices[b+1];avg[a+2]+=vertices[b+2];avg[a+3]++;
   }
   for(let j=0;j<count;j++){
    if(!avg[4*j+3])continue;
    for(let k=0;k<3;k++)vertices[3*j+k]=.48*vertices[3*j+k]+.52*avg[4*j+k]/avg[4*j+3];
   }
  }
  // Smooth normals from the density gradient are independent of changes
  // in the triangle diagonals or the number of cells crossing the surface.
  if(mud)for(let i=0;i<count*3;i+=3){
   const x=vertices[i]/h-x0,y=vertices[i+1]/h-y0,z=vertices[i+2]/h-z0;
   const a=Math.floor(x),b=Math.floor(y),c=Math.floor(z);
   const u=x-a,v=y-b,w=z-c;
   let dx=0,dy=0,dz=0;
   for(let j=0;j<8;j++){
    const k=a+b*row+c*plane+corners[j];
    const weight=(j&1?u:1-u)*(j&2?v:1-v)*(j&4?w:1-w);
    dx+=weight*(field[k-1]-field[k+1]);
    dy+=weight*(field[k-row]-field[k+row]);
    dz+=weight*(field[k-plane]-field[k+plane]);
   }
   vertices[i+2]=Math.max(.002,vertices[i+2]);
   normals[i]=dx;normals[i+1]=dy;normals[i+2]=dz;
  }
  return count>0;
 }
 return (points,scene,use)=>{
  count=used=0;
  if(scene===4)cloth(points);
  else if(!volume(points,scene===6))return false;
  if(scene!==6)normals.fill(0,0,count*3);
  if(scene!==6)for(let i=0;i<used;i+=3){
   const a=3*faces[i],b=3*faces[i+1],c=3*faces[i+2];
   const x=vertices[b]-vertices[a],y=vertices[b+1]-vertices[a+1],z=vertices[b+2]-vertices[a+2];
   const u=vertices[c]-vertices[a],v=vertices[c+1]-vertices[a+1],w=vertices[c+2]-vertices[a+2];
   for(let j=0;j<3;j++){
    const p=faces[i+j]*3;
    normals[p]+=y*w-z*v;normals[p+1]+=z*u-x*w;normals[p+2]+=x*v-y*u;
   }
  }
  for(let i=0;i<3*count;i+=3){
   const length=Math.hypot(normals[i],normals[i+1],normals[i+2])||1;
   normals[i]/=length;normals[i+1]/=length;normals[i+2]/=length;
  }
  use(shader,scene);
  buffer(position,0,vertices.subarray(0,3*count),3,0);
  buffer(normal,1,normals.subarray(0,3*count),3,0);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER,element);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER,faces.subarray(0,used),gl.DYNAMIC_DRAW);
  gl.drawElements(gl.TRIANGLES,used,gl.UNSIGNED_INT,0);
  return true;
 };
}

// Clip the pane to the half-planes between this site and its neighbours.
// Each Voronoi cell belongs to one collision node, including after a break.
function glassCell(sites,x,y){
 const [a,b]=sites[x+12*y];
 let poly=[[0,0],[11,0],[11,11],[0,11]];
 for(let j=Math.max(0,y-3);j<=Math.min(11,y+3);j++){
  for(let i=Math.max(0,x-3);i<=Math.min(11,x+3);i++){
   if(i===x&&j===y)continue;
   const [c,d]=sites[i+12*j],u=c-a,v=d-b;
   const distance=p=>(p[0]-(a+c)*.5)*u+(p[1]-(b+d)*.5)*v;
   const next=[];
   let p=poly[poly.length-1],s=distance(p);
   for(const q of poly){
    const t=distance(q);
    if((s>0)!==(t>0)){
     const f=s/(s-t);
     next.push([p[0]+(q[0]-p[0])*f,p[1]+(q[1]-p[1])*f]);
    }
    if(t<=0)next.push(q);
    p=q;s=t;
   }
   poly=next;
  }
 }
 return poly;
}

function glassMesh(gl,program,shared,buffer,take){
 const shader=program(shared+`
 layout(location=0) in vec3 position;
 layout(location=1) in vec2 edge;
 out vec3 point;
 out vec2 flags;
 void main(){
  flags=edge;
  point=axes*position;
  gl_Position=project(position);
 }`,`
 in vec3 point;
 in vec2 flags;
 out vec4 color;
 void main(){
  vec3 n=normalize(cross(dFdx(point),dFdy(point)));
  float grazing=pow(1.-abs(n.z),3.);
  vec3 r=reflect(vec3(0,0,-1),n);
  float dist=(1.-flags.x)/max(.0001,fwidth(flags.x));
  float line=flags.y*(1.-smoothstep(.0,1.35,dist));
  float reflection=1.-smoothstep(.04,.21,abs(r.x+.28*r.y+.31*point.x-.13*point.y-.53));
  float sky=smoothstep(-.45,.82,r.y+.32*point.y);
  vec3 tint=mix(vec3(.12,.36,.4),vec3(.69,.90,.96),sky);
  float shine=.56*grazing+.33*reflection+.8*line;
  color=vec4(mix(tint,vec3(.91,.99,1.),min(shine,1.)),min(1.,.21+.1*sky+shine));
 }`);
 // Match the five open-box faces and insertion order of vessel().
 const ids=new Int16Array(1728),patches=[];
 const c=Math.cos(.25),s=Math.sin(.25);
 const basis={1:[c,0,-s],12:[0,1,0],144:[s,0,c]};
 const noise=i=>{const x=Math.sin(392.29*i+4.1)*346.77;return x-Math.floor(x)};
 let count=0,size=0;
 for(let z=0;z<12;z++)for(let y=0;y<12;y++)for(let x=0;x<12;x++){
  if(!z||!x||x===11||!y||y===11)ids[x+12*y+144*z]=count++;
 }
 if(count!==take.linked)throw Error('Mismatched glass topology');
 const pair=(a,b)=>Math.min(a,b)*count+Math.max(a,b);
 const cracks=new Uint8Array(count*count);
 const corners=new Map(),missing=[];
 const start=take.frames[0][3];
 // Adjacent panes use the same sites on the lip and folds. Each cell has
 // its own copy of a corner so a failed bond can separate the two sides.
 for(const [offset,u,v] of [[0,1,12],[0,1,144],[132,1,144],[0,12,144],[11,12,144]]){
  const sites=Array.from({length:144},(_,k)=>{
   const x=k%12,y=Math.floor(k/12),id=ids[offset+x*u+y*v];
   const border=x===0||x===11||y===0||y===11;
   return [x+(x&&x<11?(border?.45:.74)*(noise(2*id)-.5):0),
           y+(y&&y<11?(border?.45:.74)*(noise(2*id+1)-.5):0)];
  });
  const sides=new Map();
  for(let y=0;y<12;y++)for(let x=0;x<12;x++){
   const k=offset+x*u+y*v,id=ids[k];
   const ring=glassCell(sites,x,y).map(([a,b])=>{
    const key=[1,12,144].map(axis=>Math.round(1e5*(Math.floor(offset/axis)%12+
      (axis===u?a:axis===v?b:0)))).join(',');
    if(!corners.has(key))corners.set(key,[]);
    const point={id,key,a,b,owner:patches.length,next:-1,x:0,y:0,z:0,join:-1,bevel:0,group:0,limit:.014};
    corners.get(key).push(point);
    return point;
   });
   for(let j=0;j<ring.length;j++){
    const a=ring[j],b=ring[(j+1)%ring.length];
    const limit=.095*.28*Math.hypot(a.a-b.a,a.b-b.b);
    a.limit=Math.min(a.limit,limit);b.limit=Math.min(b.limit,limit);
    const other=sides.get(b.key+'/'+a.key);
    if(other){
     a.join=other.join=pair(id,other.id);
     a.next=other.owner;other.next=a.owner;
    }else{
     a.bevel=v===144&&a.b===11&&b.b===11?1:.42;
     sides.set(a.key+'/'+b.key,a);
    }
   }
   patches.push({id,ring,x,y,u:basis[u],v:basis[v],seen:false,depth:0,order:patches.length});
   size+=ring.length*3;
  }
 }
 // Cells that meet only by the jitter of a site need not have a bond.
 for(const group of corners.values())for(const a of group)for(const b of group){
  if(a.id>=b.id)continue;
  const i=a.id*3,j=b.id*3;
  if(Math.hypot(start[i]-start[j],start[i+1]-start[j+1],start[i+2]-start[j+2])>170)missing.push(pair(a.id,b.id));
 }
 const vertices=new Float32Array(size*3),edges=new Float32Array(size*2);
 const position=gl.createBuffer(),flags=gl.createBuffer();
 function vertex(x,y,z,at,edge,bevel){
  vertices[3*at]=x;vertices[3*at+1]=y;vertices[3*at+2]=z;
  edges[2*at]=edge;edges[2*at+1]=bevel;
 }
 // Weld only corners that still share intact links. Reconstruct from the
 // current frame for both seeking and live interaction.
 function weld(group){
  for(let i=0;i<group.length;i++){
   const a=group[i];
   a.group=i;
   // A third neighbour cannot rejoin the two sides of a crack.
   for(let j=0;j<i;j++){
    const g=group[j].group;
    if(g!==j)continue;
    let intact=true;
    for(let k=j;k<i;k++){
     if(group[k].group===g&&cracks[pair(a.id,group[k].id)]){intact=false;break}
    }
    if(intact){a.group=g;break}
   }
  }
  for(let j=0;j<group.length;j++){
   let x=0,y=0,z=0,n=0;
   for(const p of group)if(p.group===j){x+=p.x;y+=p.y;z+=p.z;n++}
   if(n<2)continue;
   x/=n;y/=n;z/=n;
   // Do not turn a shard inside out when neighbouring fits diverge.
   for(const p of group)if(p.group===j){
    const t=Math.min(1,Math.max(0,(1-Math.hypot(x-p.x,y-p.y,z-p.z)/p.limit)*1.4));
    p.x+=t*(x-p.x);p.y+=t*(y-p.y);p.z+=t*(z-p.z);
   }
  }
 }
 // Fit both in-plane directions to each connected part of a pane.
 // A small prior from the solver supplies the missing axis for a sliver.
 const order=patches.slice(),stack=new Int32Array(order.length);
 const U=new Float64Array(3),V=new Float64Array(3),origin=new Float64Array(3);
 function fit(first,data,spin,axes){
  stack[0]=first.order;first.seen=true;
  let n=1,cx=0,cy=0;
  origin.fill(0);
  for(let j=0;j<n;j++){
   const p=order[stack[j]];
   cx+=p.x;cy+=p.y;
   for(let a=0;a<3;a++)origin[a]+=data[3*p.id+a];
   for(const e of p.ring){
    if(e.join<0||cracks[e.join]||order[e.next].seen)continue;
    order[e.next].seen=true;stack[n++]=e.next;
   }
  }
  cx/=n;cy/=n;
  const t=first.id*4;
  const inv=1/(Math.hypot(spin[t],spin[t+1],spin[t+2],spin[t+3])||1);
  const x=spin[t]*inv,y=spin[t+1]*inv,z=spin[t+2]*inv,w=spin[t+3]*inv;
  const prior=.025;
  function seed(axis,out){
   const [l,m,r]=axis;
   const a=2*(y*r-z*m),b=2*(z*l-x*r),d=2*(x*m-y*l);
   out[0]=prior*.095*(l+w*a+y*d-z*b);
   out[1]=prior*.095*(m+w*b+z*a-x*d);
   out[2]=prior*.095*(r+w*d+x*b-y*a);
  }
  seed(first.u,U);seed(first.v,V);
  for(let a=0;a<3;a++)origin[a]/=n;
  let uu=prior,uv=0,vv=prior;
  for(let j=0;j<n;j++){
   const p=order[stack[j]],u=p.x-cx,v=p.y-cy;
   uu+=u*u;uv+=u*v;vv+=v*v;
   for(let a=0;a<3;a++){
    const d=data[3*p.id+a]-origin[a];
    U[a]+=u*d;V[a]+=v*d;
   }
  }
  for(let a=0;a<3;a++){
   const u=U[a],v=V[a];
   U[a]=vv*u-uv*v;V[a]=uu*v-uv*u;
  }
  // Fade out floor alignment near vertical. The projected winding can
  // flip from one tick to the next even on an almost stationary edge.
  const nz=U[0]*V[1]-U[1]*V[0];
  const area=Math.hypot(nz,U[1]*V[2]-U[2]*V[1],U[2]*V[0]-U[0]*V[2]);
  const facing=Math.abs(nz)/Math.max(area,1e-14);
  const floor=Math.min(1,Math.max(0,(.095-origin[2])/.047))*
    Math.min(1,Math.max(0,(facing-.12)/.5));
  if(floor>0){
   const side=nz<0?-1:1;
   const a=U[0]+side*V[1],b=U[1]-side*V[0];
   U[0]+=floor*(a-U[0]);U[1]+=floor*(b-U[1]);U[2]*=1-floor;
   V[0]+=floor*(-side*b-V[0]);V[1]+=floor*(side*a-V[1]);V[2]*=1-floor;
  }
  const lu=Math.hypot(...U)||1;
  for(let a=0;a<3;a++)U[a]/=lu;
  const skew=U[0]*V[0]+U[1]*V[1]+U[2]*V[2];
  for(let a=0;a<3;a++)V[a]-=skew*U[a];
  const lv=Math.hypot(...V)||1;
  for(let a=0;a<3;a++){U[a]*=.095;V[a]*=.095/lv}
  for(let j=0;j<n;j++){
   const p=order[stack[j]],i=3*p.id;
   const dx=data[i]-origin[0]-(p.x-cx)*U[0]-(p.y-cy)*V[0];
   const dy=data[i+1]-origin[1]-(p.x-cx)*U[1]-(p.y-cy)*V[1];
   const dz=data[i+2]-origin[2]-(p.x-cx)*U[2]-(p.y-cy)*V[2];
   // While a pane is still tearing, stay near each actual contact.
   const follow=Math.max(0,1-.022/Math.max(.022,Math.hypot(dx,dy,dz)));
   p.depth=axes[2]*data[i]+axes[5]*data[i+1]+axes[8]*data[i+2];
   let lowest=.002;
   for(const q of p.ring){
    const u=q.a-cx,v=q.b-cy;
    q.x=origin[0]+u*U[0]+v*V[0]+dx*follow;
    q.y=origin[1]+u*U[1]+v*V[1]+dy*follow;
    q.z=origin[2]+u*U[2]+v*V[2]+dz*follow-.038*floor;
    lowest=Math.min(lowest,q.z);
   }
   if(lowest<.002)for(const q of p.ring)q.z+=.002-lowest;
  }
 }
 return (data,spin,use,axes,broken)=>{
  cracks.fill(0);
  for(const key of broken)cracks[key]=1;
  for(const key of missing)cracks[key]=1;
  for(const p of order)p.seen=false;
  for(const p of order)if(!p.seen)fit(p,data,spin,axes);
  for(const group of corners.values())weld(group);
  patches.sort((a,b)=>a.depth-b.depth||a.order-b.order);
  let index=0;
  for(const {ring} of patches){
   let x=0,y=0,z=0;
   for(const p of ring){x+=p.x;y+=p.y;z+=p.z}
   x/=ring.length;y/=ring.length;z/=ring.length;
   for(let j=0;j<ring.length;j++){
    const a=ring[j],b=ring[(j+1)%ring.length];
    const edge=a.join<0?a.bevel:.53*cracks[a.join];
    vertex(x,y,z,index++,0,edge);
    vertex(a.x,a.y,a.z,index++,1,edge);
    vertex(b.x,b.y,b.z,index++,1,edge);
   }
  }
  use(shader,0);
  buffer(position,0,vertices,3,0);buffer(flags,1,edges,2,0);
  gl.enable(gl.BLEND);gl.depthMask(false);
  gl.drawArrays(gl.TRIANGLES,0,size);
  gl.depthMask(true);gl.disable(gl.BLEND);
 };
}
