import fs from 'fs';
import * as topojson from 'topojson-client';
const topo=JSON.parse(fs.readFileSync('node_modules/world-atlas/land-110m.json'));
const land=topojson.feature(topo,topo.objects.land);
const rings=[];
for(const f of (land.type==='FeatureCollection'?land.features:[land])){
 const g=f.geometry; const polys=g.type==='Polygon'?[g.coordinates]:g.coordinates;
 for(const p of polys) for(const r of p) rings.push(r);
}
let n=0; const parts=[]; 
const head=Buffer.alloc(4); head.writeUInt32LE(rings.length); parts.push(head);
for(const r of rings){ const b=Buffer.alloc(4+r.length*4); b.writeUInt32LE(r.length,0);
 r.forEach(([lo,la],i)=>{b.writeInt16LE(Math.round(lo*100),4+i*4); b.writeInt16LE(Math.round(la*100),6+i*4)}); parts.push(b); n+=r.length;}
fs.writeFileSync('/tmp/ob3/layers/land.bin',Buffer.concat(parts));
console.log(rings.length,n);
