// SPDX-License-Identifier: GPL-3.0-or-later
import { applyTheme } from "./vendor/gc-ui/theme.js";
import { displayPath, ProtocolError } from "../sdk/discovery.mjs";
import { places, root, parentPath, breadcrumbPaths, fileLabel, requestFor, sampleResponse, selectionSummary } from "./sample.mjs";

const $=id=>document.getElementById(id);
const icons=new Set(["home","folder","file","shield","lock","arrowLeft","arrowRight","chevronRight","search","close","info","list","grid"]);
function icon(name) {
  if(!icons.has(name)) throw new Error("Unknown icon");
  const svg=document.createElementNS("http://www.w3.org/2000/svg","svg");
  svg.setAttribute("class","glyph");svg.setAttribute("aria-hidden","true");svg.setAttribute("focusable","false");
  const use=document.createElementNS("http://www.w3.org/2000/svg","use");
  use.setAttribute("href","vendor/gc-ui/gc-icons.svg#gc-icon-"+name);
  svg.append(use);return svg;
}
function labelText(text) { const node=document.createElement("bdi");node.textContent=text;return node; }
function element(tag,className,text) { const n=document.createElement(tag);if(className)n.className=className;if(text!==undefined)n.textContent=text;return n; }
function button(text,fn,cls="gc-button gc-button--quiet") { const b=element("button",cls,text);b.type="button";b.addEventListener("click",fn);return b; }
for(const el of document.querySelectorAll("[data-icon]")) el.append(icon(el.dataset.icon));

let path=root,query="",history=[root],cursor=0,inspected=null,visible=[],epoch=0,detailEpoch=0,lastDetailTrigger=null;
const checked=new Set();
const kindLabel={file:"File",directory:"Folder",symlink:"Link",other:"Other"};
const theme=$("appearance");
theme.addEventListener("change",()=>applyTheme(document.documentElement,{mode:theme.value,accent:"ember"}));
applyTheme(document.documentElement,{mode:theme.value,accent:"ember"});
function scenario(){return $("scenario").value;}
function closeDetails(restore=false) {
  detailEpoch++;inspected=null;$("inspector").hidden=true;$("detail-body").replaceChildren();
  for(const row of $("entries").children){row.classList.remove("inspected");row.querySelector(".inspect-trigger").setAttribute("aria-expanded","false");}
  if(restore&&lastDetailTrigger?.isConnected)lastDetailTrigger.focus();
  lastDetailTrigger=null;
}
function updateNav(){
  $("back").disabled=cursor===0;$("forward").disabled=cursor===history.length-1;$("up").disabled=path===root;
  $("heading").replaceChildren(labelText(query?"Search":path===root?"Home":fileLabel(path)));
  for(const el of $("places").children) {
    if(el.dataset.path===path)el.setAttribute("aria-current","page");else el.removeAttribute("aria-current");
  }
  const nodes=[];
  for(const [i,part] of breadcrumbPaths(path).entries()){
    if(i)nodes.push(element("span","crumb-separator","/"));
    const label=part===root?"Home":fileLabel(part);
    if(part===path){const n=element("span");n.setAttribute("aria-current","location");n.append(labelText(label));nodes.push(n);}
    else {const b=button("",()=>navigate(part));b.append(labelText(label));nodes.push(b);}
  }
  $("breadcrumbs").replaceChildren(...nodes);
  $("breadcrumbs").hidden=path===root&&!query;
  $("clear").hidden=!query;
}
function navigate(next,push=true){
  if(push&&next!==path){history=history.slice(0,cursor+1);history.push(next);if(history.length>128)history.shift();cursor=history.length-1;}
  path=next;query="";$("query").value="";load();
}
for(const place of places){
  const b=button("",()=>navigate(place.path_hex));
  b.dataset.path=place.path_hex;b.append(icon(place.icon),labelText(place.label));$("places").append(b);
}
$("back").addEventListener("click",()=>{if(cursor>0)navigate(history[--cursor],false);});
$("forward").addEventListener("click",()=>{if(cursor<history.length-1)navigate(history[++cursor],false);});
$("up").addEventListener("click",()=>navigate(parentPath(path)));
$("search-form").addEventListener("submit",e=>{e.preventDefault();query=$("query").value;load();});
$("clear").addEventListener("click",()=>{query="";$("query").value="";load();$("query").focus();});
$("scenario").addEventListener("change",()=>load());
$("sort").addEventListener("change",()=>{closeDetails();renderRows();});
function setView(view){
  $("listing").dataset.view=view;
  $("view-list").setAttribute("aria-pressed",String(view==="list"));
  $("view-grid").setAttribute("aria-pressed",String(view==="grid"));
}
$("view-list").addEventListener("click",()=>setView("list"));
$("view-grid").addEventListener("click",()=>setView("grid"));
setView("list");
$("select-all").addEventListener("click",()=>{for(const f of visible)checked.add(f.path_hex);updateSelection();$("clear-selection").focus();});
$("clear-selection").addEventListener("click",()=>{checked.clear();updateSelection();$("select-all").focus();});
$("retry").addEventListener("click",()=>load());
$("close-details").addEventListener("click",()=>closeDetails(true));
document.addEventListener("keydown",e=>{
  if(e.key==="Escape"&&!$("inspector").hidden){e.preventDefault();closeDetails(true);}
  else if(e.key==="Escape"&&checked.size&&$("main").contains(document.activeElement)
    && !document.activeElement.matches("input[type=search],select")){e.preventDefault();checked.clear();updateSelection();}
  else if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==="a"&&$("entries").contains(document.activeElement)){
    e.preventDefault();for(const f of visible)checked.add(f.path_hex);updateSelection();
  }
});
function sizeLabel(bytes){
  if(bytes===null)return "—";
  const n=BigInt(bytes);
  for(const [unit,div] of [["TiB",1099511627776n],["GiB",1073741824n],["MiB",1048576n],["KiB",1024n]]){
    if(n>=div){const tenth=(n*10n+div/2n)/div;return (tenth/10n)+"."+(tenth%10n)+" "+unit;}
  }
  return bytes+" B";
}
function updateSelection(){
  const summary=selectionSummary(visible,checked);
  for(const row of $("entries").children){
    const active=checked.has(row.dataset.path);
    row.classList.toggle("checked",active);
    row.querySelector("input[type=checkbox]").checked=active;
  }
  $("select-all").disabled=visible.length===0||summary.count===visible.length;
  $("clear-selection").hidden=summary.count===0;
  $("selection-summary").hidden=summary.count===0;
  $("selection-summary").textContent=summary.count+" selected · "+sizeLabel(summary.bytes)+" known file size"+
    (summary.unknown?" · "+summary.unknown+" unknown sizes":"");
}
function renderRows(){
  const order=$("sort").value;
  const byName=(a,b)=>fileLabel(a.path_hex).localeCompare(fileLabel(b.path_hex),undefined,{numeric:true})||a.path_hex.localeCompare(b.path_hex);
  const rows=[...visible].sort((a,b)=>{
    if(order==="size"){const x=BigInt(a.bytes??"0"),y=BigInt(b.bytes??"0");if(x!==y)return x>y?-1:1;}
    if(order==="kind"){const diff=a.kind.localeCompare(b.kind);if(diff)return diff;}
    if(a.kind==="directory"&&b.kind!=="directory")return -1;
    if(b.kind==="directory"&&a.kind!=="directory")return 1;
    return byName(a,b);
  }).map(f=>{
    const row=element("li","file-row"+(inspected===f.path_hex?" inspected":""));
    row.dataset.path=f.path_hex;
    const select=element("label","select-target");
    const checkbox=element("input");checkbox.type="checkbox";
    checkbox.setAttribute("aria-label","Select "+f.display_path);
    checkbox.checked=checked.has(f.path_hex);
    checkbox.addEventListener("change",()=>{if(checkbox.checked)checked.add(f.path_hex);else checked.delete(f.path_hex);updateSelection();});
    select.append(checkbox);
    const name=element("button","file-name");name.type="button";
    name.append(icon(f.kind==="directory"?"folder":"file"));
    const texts=element("span","name-text");texts.append(labelText(fileLabel(f.path_hex)));
    if(query){const context=element("small");context.append(labelText(displayPath(parentPath(f.path_hex))));texts.append(context);}
    name.append(texts);name.addEventListener("click",()=>f.kind==="directory"?navigate(f.path_hex):showDetails(f.path_hex,name,row));
    const info=button("",()=>showDetails(f.path_hex,info,row),"gc-button gc-button--quiet gc-button--icon");
    info.classList.add("inspect-trigger");info.setAttribute("aria-controls","inspector");info.setAttribute("aria-expanded",String(inspected===f.path_hex));info.setAttribute("aria-label","Details for "+f.display_path);info.append(icon("info"));
    row.append(select,name,element("span","type",kindLabel[f.kind]),element("span","size",sizeLabel(f.bytes)),info);
    return row;
  });
  $("entries").replaceChildren(...rows);
  $("columns").hidden=rows.length===0;
  updateSelection();
}
function showEmpty(title,description,retry=false){
  $("empty-title").textContent=title;$("empty-description").textContent=description;$("empty").hidden=false;$("retry").hidden=!retry;
}
function finishError(code){
  $("summary").textContent="No result available";
  const [title,message]=code==="denied"?["Access denied","The sample request was refused. No file metadata was returned."]:
    code==="invalid_request"?["Invalid search","Enter a filename query within the request limit."]:
    ["Storage unavailable","The simulated source could not return metadata."];
  showEmpty(title,message,code!=="invalid_request");$("status").textContent=title;
  $("listing").setAttribute("aria-busy","false");
}
async function load(){
  const ticket=++epoch;closeDetails();checked.clear();updateNav();
  visible=[];renderRows();$("empty").hidden=true;$("status").textContent="Loading sample metadata…";
  $("summary").textContent="Loading…";$("listing").setAttribute("aria-busy","true");
  const target=path,search=query,state=scenario();
  // Yield one frame so loading state is rendered. No network or persistence.
  await new Promise(resolve=>requestAnimationFrame(()=>resolve()));
  if(ticket!==epoch)return;
  let result;
  try { result=sampleResponse(requestFor(search?"search":"list",target,search),state); }
  catch(err){finishError(err instanceof ProtocolError&&err.code==="invalid_request"?"invalid_request":"unavailable");return;}
  if(result.status==="error"){finishError(result.code);return;}
  visible=result.entries;renderRows();
  $("summary").textContent=visible.length+" "+(visible.length===1?"item":"items")+(result.incomplete?" shown":"");
  $("status").textContent=result.incomplete?"Incomplete results — additional sample items may not be shown.":"";
  if(!visible.length)showEmpty(result.incomplete?"No items returned yet":search?"No matching files":"Empty folder",
    result.incomplete?"The simulated scan was incomplete.":search?"Try a different filename.":"This sample folder contains no files.");
  $("listing").setAttribute("aria-busy","false");
}
async function showDetails(target,trigger,row){
  const ticket=++detailEpoch;inspected=target;lastDetailTrigger=trigger;
  for(const el of $("entries").children){el.classList.toggle("inspected",el===row);el.querySelector(".inspect-trigger").setAttribute("aria-expanded",String(el===row));}
  $("inspector").hidden=false;$("detail-body").replaceChildren(element("p","","Loading metadata…"));
  await new Promise(resolve=>requestAnimationFrame(()=>resolve()));
  if(ticket!==detailEpoch)return;
  let result;
  try{result=sampleResponse(requestFor("inspect",target),scenario());}
  catch{result={status:"error",code:"unavailable"};}
  if(result.status!=="ok"){ $("detail-body").replaceChildren(element("p","",result.code==="denied"?"Access denied":"Metadata unavailable"));return; }
  const f=result.entry,hero=element("div","detail-hero");hero.append(icon(f.kind==="directory"?"folder":"file"));
  const name=element("h3");name.append(labelText(fileLabel(f.path_hex)));
  const dl=element("dl");
  for(const [key,value] of [["Type",kindLabel[f.kind]],["Size",f.bytes===null?"Not reported":f.bytes+" bytes"],["Location",f.display_path],["Source","Synthetic fixture"]]){
    const dt=element("dt","",key),dd=element("dd");dd.append(labelText(value));dl.append(dt,dd);
  }
  $("detail-body").replaceChildren(hero,name,dl,element("p","detail-note","Metadata only. Content, timestamps, permissions and integrity have not been inspected."));
  // On narrow screens the details pane is below the list; focus its close control.
  $("close-details").focus();
}
load();
