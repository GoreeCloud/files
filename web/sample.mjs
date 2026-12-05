// SPDX-License-Identifier: GPL-3.0-or-later
import { buildRequest, decodeResponse, pathHex, displayPath } from "../sdk/discovery.mjs";
const enc = new TextEncoder();
const p = text => pathHex(enc.encode(text));
const root = p(".");
const entry = (name,kind,bytes=null) => Object.freeze({path_hex:p(name),kind,bytes});
const files = Object.freeze([
  entry("Documents","directory"),entry("Pictures","directory"),entry("Downloads","directory"),entry("Projects","directory"),
  entry("Empty","directory"),entry("Welcome.txt","file","2048"),entry("Family budget.xlsx","file","48312"),
  entry("Documents/Reference","directory"),entry("Documents/Reading list.pdf","file","183674"),
  entry("Documents/Household notes.txt","file","4803"),entry("Documents/Reference/Guide.pdf","file","943182"),
  entry("Pictures/Weekend","directory"),entry("Pictures/Landscape.jpg","file","2984192"),entry("Pictures/Weekend/Trail.jpg","file","5103402"),
  entry("Downloads/Manual.pdf","file","1024000"),entry("Projects/Ideas.md","file","721"),
  entry("Projects/Archive","directory"),entry("Projects/Archive/Plan.md","file","4592"),
  Object.freeze({path_hex:pathHex(new Uint8Array([114,97,119,45,255])),kind:"file",bytes:"3"}),
  entry("A <sample> & notes.txt","file","765"),entry(".hidden-example","file","2")
]);
const places = Object.freeze([".","Documents","Pictures","Downloads","Projects","Empty"].map((name,i)=>Object.freeze({
  label:i===0?"Home":name,path_hex:p(name),icon:i===0?"home":"folder"
})));
export { places, root };
export function parentPath(path) {
  if (path===root) return root;
  for(let i=path.length-2;i>=0;i-=2) if(path.slice(i,i+2)==="2f") return path.slice(0,i);
  return root;
}
export function breadcrumbPaths(path) {
  const out=[path];
  while(out[0]!==root) out.unshift(parentPath(out[0]));
  return out;
}
function relativeParts(path,base) {
  const prefix=base===root?"":base+"2f";
  if(!path.startsWith(prefix)||path===base) return null;
  const raw=path.slice(prefix.length);
  if(!raw) return null;
  const out=[];let start=0;
  for(let i=0;i<raw.length;i+=2) if(raw.slice(i,i+2)==="2f"){out.push(raw.slice(start,i));start=i+2;}
  out.push(raw.slice(start));return out;
}
function asciiFold(byte) { return byte>=65&&byte<=90?byte+32:byte; }
function matchName(path,query) {
  const raw=Uint8Array.from(path.match(/../g),b=>Number.parseInt(b,16));
  const needle=enc.encode(query);
  for(let i=0;i<=raw.length-needle.length;i++) if(needle.every((b,j)=>asciiFold(b)===asciiFold(raw[i+j]))) return true;
  return false;
}
function failure(code) { return {version:1,status:"error",code}; }
export function requestFor(operation,path,query="") {
  const common={version:1,operation,provider:"sample-local",grant:"sample-read",path_hex:path};
  return buildRequest(operation==="inspect"?common:{...common,include_hidden:false,entries:64,scanned:10000,depth:operation==="list"?0:16,...(operation==="search"?{query}:{})});
}
export function sampleResponse(request,scenario="normal") {
  const req=buildRequest(request);
  let result;
  const target=req.path_hex===root?{path_hex:root,kind:"directory",bytes:null}:files.find(f=>f.path_hex===req.path_hex);
  if(req.provider!=="sample-local"||req.grant!=="sample-read"||req.include_hidden===true||(relativeParts(req.path_hex,root)??[]).some(part=>part.startsWith("2e"))||scenario==="denied") result=failure("denied");
  else if(scenario==="unavailable"||!target) result=failure("unavailable");
  else if(req.operation==="inspect") result={version:1,status:"ok",entry:target};
  else if(target.kind!=="directory") result=failure("unavailable");
  else {
    const candidates=files.flatMap(f=>{
      const parts=relativeParts(f.path_hex,req.path_hex);
      return parts&&parts.length<=req.depth+1?[{f,parts}]:[];
    });
    const scanned=Math.min(req.scanned,candidates.length);
    const observed=candidates.slice(0,scanned).filter(({parts})=>!parts.some(p=>p.startsWith("2e")))
      .filter(({parts})=>req.operation!=="search"||matchName(parts.at(-1),req.query)).map(({f})=>f);
    const cap=scenario==="partial"?Math.min(req.entries,2):req.entries;
    const entries=observed.slice(0,cap);
    const depthLimited=req.operation==="search"&&candidates.slice(0,scanned).some(({f,parts})=>f.kind==="directory"&&parts.length===req.depth+1&&!parts.some(p=>p.startsWith("2e")));
    const truncated=scenario==="partial"||scanned<candidates.length||entries.length<observed.length||depthLimited;
    result={version:1,status:"ok",entries,scanned,skipped_errors:0,truncated,incomplete:truncated};
  }
  // Every UI payload passes the same client validation, even in the fictional fixture.
  return decodeResponse(enc.encode(JSON.stringify(result)),req);
}
export function fileLabel(path) { return displayPath(path).split("/").at(-1); }

// Aggregate only the currently returned exact byte identifiers. Unknown sizes
// (including folders) are not guessed; the total is not recursive.
export function selectionSummary(entries,selected) {
  let count=0,files=0,folders=0,unknown=0,total=0n;
  for(const entry of entries) {
    if(!selected.has(entry.path_hex))continue;
    count++;
    if(entry.kind==="file")files++;
    if(entry.kind==="directory")folders++;
    if(entry.bytes===null)unknown++;
    else total+=BigInt(entry.bytes);
  }
  return Object.freeze({count,files,folders,unknown,bytes:total.toString()});
}
