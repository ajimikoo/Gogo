/* Development only. Run after --snapshot-dir artifacts/laguna/native.
   Uses an isolated headless Chrome profile and the checked-in local HTML. */
const fs = require('node:fs'), path = require('node:path');
const out = 'artifacts/laguna/comparison/';
fs.mkdirSync(out, {recursive:true});
const chrome = require('node:child_process').spawn(
  process.env.CHROME_PATH || 'C:/Program Files/Google/Chrome/Application/chrome.exe',
  ['--headless','--remote-debugging-pipe','--disable-background-networking','--no-first-run',
   '--user-data-dir='+path.resolve(out+'profile-'+process.pid)],
  {stdio:['ignore','ignore','ignore','pipe','pipe']});
let sequence=0, buffer='', sessionId;
const requests = new Map();
chrome.stdio[4].setEncoding('utf8').on('data', chunk => {
  buffer+=chunk;
  while(buffer.includes('\0')){
    const end=buffer.indexOf('\0');
    const {id,result,error}=JSON.parse(buffer.slice(0,end));
    buffer=buffer.slice(end+1);
    const pending=requests.get(id);
    if(!pending) continue;
    requests.delete(id);
    if(error) pending.reject(Error(error.message));
    else pending.resolve(result);
  }
});
function send(method,params={}){
  return new Promise((resolve,reject)=>{
    const id=++sequence;
    requests.set(id,{resolve,reject});
    chrome.stdio[3].write(JSON.stringify({id,method,params,sessionId})+'\0');
  });
}
async function evaluate(fn,...args){
  const {result,exceptionDetails}=await send('Runtime.evaluate',{
    expression:'('+fn.toString()+')(...'+JSON.stringify(args)+')',
    returnByValue:true,awaitPromise:true});
  if(exceptionDetails) throw Error(exceptionDetails.exception?.description);
  return result.value;
}
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
function measure(){
  const shell=document.querySelector('#islandShell');
  const o=shell.getBoundingClientRect();
  const children=[shell,...shell.querySelectorAll('*')].filter(el=>el.clientWidth &&
    el.checkVisibility({opacityProperty:true,visibilityProperty:true}));
  return children.map(el=>{
    const b=el.getBoundingClientRect(),c=getComputedStyle(el);
    return {name:el.id||el.getAttribute('class'),x:b.x-o.x,y:b.y-o.y,w:b.width,h:b.height,
      family:c.fontFamily,size:c.fontSize,weight:c.fontWeight,tracking:c.letterSpacing,
      color:c.color,gap:c.gap,padding:c.padding,radius:c.borderRadius,opacity:c.opacity,
      origin:c.transformOrigin, text:el.innerText?.slice(0,100)};
  });
}
// Align by the canvas midpoint and top edge only. Preserve all raw RGB differences.
async function compare(reference,native){
  const [a,b]=await Promise.all([reference,native].map(async data=>{
    const img=new Image();img.src='data:image/png;base64,'+data;await img.decode();return img;
  }));
  const canvas=document.createElement('canvas');
  const w=canvas.width=b.width,h=canvas.height=b.height;
  const ctx=canvas.getContext('2d',{willReadFrequently:true});
  ctx.drawImage(a,Math.round((w-a.width)/2),0);
  const snap=()=>canvas.toDataURL().split(',')[1];
  const ref=snap(),pixels=ctx.getImageData(0,0,w,h);
  ctx.globalAlpha=.5;ctx.drawImage(b,0,0);
  const overlay=snap();
  ctx.globalAlpha=1;ctx.drawImage(b,0,0);
  const diff=ctx.getImageData(0,0,w,h);
  // Measure the dark shell's outer edges independently of the text inside.
  const row=Math.floor((h-14)/2);
  const dark=x=>diff.data[(row*w+x)*4]<128;
  let left=0,right=w-1;
  while(left<w&&!dark(left)) left++;
  while(right>=0&&!dark(right)) right--;
  const centerErrorPx=(left+right+1-w)/2;
  let sum=0,changed=0;
  for(let i=0;i<diff.data.length;i+=4){
    let delta=0;
    for(let j=i;j<i+3;j++){
      diff.data[j]=Math.abs(pixels.data[j]-diff.data[j]);delta+=diff.data[j];
    }
    sum+=delta;if(delta)changed++;
  }
  ctx.putImageData(diff,0,0);
  return {ref,overlay,diff:snap(),w,h,changed,centerErrorPx,mae:sum/(3*w*h)};
}
async function main(){
  const {targetId}=await send('Target.createTarget',{url:'about:blank'});
  sessionId=(await send('Target.attachToTarget',{targetId,flatten:true})).sessionId;
  const capture=fs.readFileSync('artifacts/laguna/capture.log','utf8');
  const geometry=new Map([...capture.matchAll(/^(\w+) body=([\d.]+)x([\d.]+) shoulder=([\d.]+) dpi=([\d.]+)/gm)].map(([,name,w,h,s,dpi])=>[name,{nativeW:Number(w)+2*s,nativeH:Number(h),dpi:Number(dpi)}]));
  async function compareCase(record,data){
    const base=out+record.name;
    const file='artifacts/laguna/native/'+record.name+'.png';
    if(!record.name||!geometry.has(record.name)) return;
    const {ref,overlay,diff,mae,changed,w,h,centerErrorPx}=await evaluate(compare,data,fs.readFileSync(file,'base64'));
    for(const [suffix,img] of Object.entries({ref,overlay,diff}))
      fs.writeFileSync(base+'-'+suffix+'.png',Buffer.from(img,'base64'));
    Object.assign(record,geometry.get(record.name),{crop:[w,h],mae,changed,centerErrorPx});
  }
  if(process.argv.includes('--reuse')){
    const records=JSON.parse(fs.readFileSync(out+'results.json','utf8'));
    for(const record of records) if(record.name)
      await compareCase(record,fs.readFileSync(out+record.name+'.png','base64'));
    fs.writeFileSync(out+'results.json',JSON.stringify(records,null,2));
    return;
  }
  const results=[];
  const scale=Number(process.argv[2]||1.25);
  for(const width of [1366,649,650,460,380,320]){
    await send('Emulation.setDeviceMetricsOverride',{width,height:768,deviceScaleFactor:scale,mobile:false});
    if(width!==1366) await evaluate(()=>localStorage.clear());
    await send('Page.navigate',{url:require('node:url').pathToFileURL(path.resolve('docs/design/gogoisland_apple_mockup.html')).href});
    await wait(850);
    const cases=width===1366?[
      ['dockExpand','04_expanded_music'],['btnToggleLyrics','05_expanded_music_lyrics'],
      ['btnToggleLyrics'],['btnWidgetPicker','extra_mode_grid'],['btnWidgetPicker'],
      ['2','09_timer'],['1'],['edgeNoMedia','12_no_media'],['dockCompact','01_idle_notch'],
      ['edgeNoMedia'],['dockCompact','03_compact_music'],['trigMicHud','mic_live'],
      ['trigMicHud','mic_muted'],['trigMicHud','mic_live_again'],['trigCapsHud','caps'],
      ['trigVol','11_volume_hud'],['trigCharge','charging'],['trigBtConnect','bluetooth'],
      ['trigBattery20','warning'],['trigLowBat','battery'],['btnHudBatterySaver','saver'],
      ['trigFocusDone','focus_done'],['trigCall','incoming'],['btnCallAccept','connected'],
      ['btnHudPomoNext'],['dockFullscreen'],['dockFsStyle']
    ]:[['dockExpand'],['1'],['btnToggleLyrics'],['edgeNoLyrics'],['2']];
    for(const [key,name] of cases){
      await evaluate(k=>{
        if(k==='1'||k==='2') document.dispatchEvent(new KeyboardEvent('keydown',{key:k,bubbles:true}));
        else document.getElementById(k).click();
      },key);
      await wait(720);
      const boxes=await evaluate(measure);
      const base=out+(name||width+'-'+key);
      fs.writeFileSync(base+'.json',JSON.stringify(boxes,null,2));
      const {data}=await send('Page.captureScreenshot',{clip:{
        x:Math.max(0,width/2-350),y:0,width:Math.min(width,700),height:340,scale:1}});
      fs.writeFileSync(base+'.png',Buffer.from(data,'base64'));
      const record={width,key,name,w:boxes[0]?.w,h:boxes[0]?.h};
      await compareCase(record,data);
      results.push(record);
      fs.writeFileSync(out+'results.json',JSON.stringify(results,null,2));
    }
  }
}
main().catch(e=>{console.error(e);process.exitCode=1}).finally(()=>send('Browser.close'));
