const {chromium}=require('playwright');
(async()=>{const b=await chromium.launch();const p=await b.newPage({viewport:{width:880,height:580},deviceScaleFactor:2});
for(const n of ['welcome','done','mosque','globe_under','globe_over','plaza','minaret']){
await p.goto('file:///tmp/ob3/layers/'+n+'.html');await p.waitForTimeout(1500);
await p.screenshot({path:'/tmp/ob3/layers/'+n+'.png',omitBackground:true});}
await b.close();})();
