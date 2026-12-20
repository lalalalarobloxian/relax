/* Relax™ SPA — real playback + EQ + SmartRank + library + cloud account. No trackers, no ads. */
const $=(s)=>document.querySelector(s);
const api=(p,o={})=>fetch(p,o).then(r=>r.ok?r.json():r.json().catch(()=>({})).then(e=>e)).catch(()=>({}));
const apiText=(p)=>fetch(p).then(r=>r.text()).catch(()=>'');
const form=(o)=>new URLSearchParams(o).toString();
const H={'Content-Type':'application/x-www-form-urlencoded'};
const signalTimeout=(ms)=> (typeof AbortSignal!=='undefined'&&AbortSignal.timeout)?AbortSignal.timeout(ms):undefined;

let settings={},queue=[],index=-1,playing=false,shuffle=false,repeat='off',muted=false,speed=1,sleepTimer=null;
try{ const savedSpeed=parseFloat(localStorage.getItem('relax.speed')); if(savedSpeed&&savedSpeed>=0.5&&savedSpeed<=2)speed=savedSpeed; }catch(e){}
let currentUser=localStorage.getItem('relax.cloud')||'',searchCache=[],favoriteKeys=new Set(),toastTimer=null,followedArtists=new Set();
let actx=null,srcNode=null,gainNode=null,eq={},analyser=null;

const audio=()=>document.getElementById('audio');
function notify(msg,ok=true){ const el=document.getElementById('toast'); if(!el)return; el.textContent=msg; el.classList.toggle('bad',!ok); el.classList.add('show'); clearTimeout(toastTimer); toastTimer=setTimeout(()=>el.classList.remove('show'),3800); }
// Widget/embed-originated toasts stay silent in release builds; enable with ?debug=1 or localStorage relax.debug=1.
const RELAX_DEBUG_UI=(()=>{try{return location.search.includes('debug=1')||localStorage.getItem('relax.debug')==='1';}catch(e){return false;}})();
function widgetMsg(msg){ if(RELAX_DEBUG_UI)notify(msg,false); }
// True inside the Android APK (Tauri mobile WebView) or any Android browser:
// used to pick the .apk update asset and enable phone-sized UI tweaks.
function isAndroidApp(){ try{ return /Android/i.test(navigator.userAgent||'')||location.protocol.startsWith('tauri:')||location.origin.includes('tauri.localhost'); }catch(e){ return false; } }
function isNativeAndroidApk(){ try{ return !!window.RelaxAndroid||location.protocol.startsWith('tauri:')||location.origin.includes('tauri.localhost'); }catch(e){ return false; } }

// ---------- views ----------
function go(view){
  document.body.dataset.view=view;
  document.querySelectorAll('.tab').forEach(t=>{const on=t.dataset.view===view;t.classList.toggle('active',on);if(t.closest('.sidebar'))t.setAttribute('aria-selected',on?'true':'false');});
  const scChip=document.getElementById('settingsChip'); if(scChip)scChip.classList.toggle('on',view==='settings');
  document.querySelectorAll('.view').forEach(v=>v.hidden=true);
  const el=document.getElementById('view-'+view);if(el)el.hidden=false;
  if(view==='settings')loadSettingsUI();
  if(view==='foryou')loadForYou('foryou2');
  if(view==='home'){loadForYou('foryou');loadProviders();}
  if(view==='settings'){ cloudStatus(); loadConnections();
    apiText('/api/faq').then(t=>{ const e=document.getElementById('faq'); if(e)e.textContent=t; });
    apiText('/api/credits').then(t=>{ const e=document.getElementById('credits'); if(e)e.textContent=t; });
  }
  if(view==='premium')renderPremium();
  if(view==='donate')renderDonate();
  if(view==='library')libTab('fav',document.querySelector('#view-library .tab'));
}

// ---------- onboarding ----------
async function finishOnboarding(){ await api('/api/settings',{method:'POST',headers:H,body:'onboarding_done=true'}); $('#onboarding').hidden=true; localStorage.setItem('relax.onboarded','1'); }

// ---------- first-run only: guided tutorial + optional taste quiz ----------
const FR_TUTORIAL=[
  {icon:'sparkles',title:'For You learns your taste',body:'Play a few songs and tap Like or Skip. Relax’s private SmartRank then builds mixes around what you actually enjoy — different for every person, and tunable anytime in Settings.'},
  {icon:'search',title:'Search your way',body:'Use the source menu next to search: All sources (YouTube, SoundCloud and the Archive included), your Local files, Radio, Internet Archive for free legal music, Podcasts, and YouTube Music. Paste any song link and it just plays. Filter by genre/author and sort on the results page.'},
  {icon:'play',title:'A proper player, underneath',body:'Shuffle, repeat, seek, speed, volume, a sleep timer, favorites, and downloads for tracks you’re allowed to keep. EQ, balance and quality presets live in Settings.'},
  {icon:'library',title:'Your library',body:'Favorites, playlists you create and open, downloads (grab everything as one ZIP), recently played, your queue, and honest listening stats — all saved on this device and synced with your cloud account.'},
  {icon:'plug',title:'Connections, in one click',body:'Add sources in Settings → Connections with no command line: radio presets, your local folder, or save your Spotify/SoundCloud/Google/Amazon app keys and press Login. Keys and sign-in tokens stay on this device only.'},
  {icon:'cloud',title:'One cloud account',body:'Create a username + password (no email, no codes). Everything — profile, settings, favorites, connections — follows you when you log in anywhere. Customize your profile in Settings → Cloud.'},
  {icon:'settings',title:'Make it yours',body:'Themes, liquid glass and 3D, colors, spacing, quality presets and every SmartRank weight are yours to tune. Appearance is cached on this device even before you log in. Found a bug? The sidebar’s Feedback button reaches us directly.'}
];
const FR_QUIZ=[
  {id:'genres',type:'multi',title:'Which sounds do you love?',hint:'Tap any that fit — this tunes your recommendations.',options:['Pop','Rock','Jazz','Classical','Hip-Hop','Electronic','Lo-Fi','Ambient','Country','Podcasts & talk']},
  {id:'mood',type:'single',title:'What do you mostly listen for?',hint:'Pick the closest one.',options:['Focus','Chill & relax','Energy','Wind down','Discover new']},
  {id:'discover',type:'range',title:'Familiar comfort, or new discoveries?',hint:'Slide toward whichever sounds more like you.'},
  {id:'quality',type:'single',title:'How hungry is your data plan?',hint:'Best quality uses more data but never downgrades a track.',options:['Data saver','Balanced','Best quality']},
  {id:'podcasts',type:'single',title:'Into podcasts?',hint:'We’ll keep the Podcasts source front and center if yes.',options:['Yes please','Not really']}
];
let frStage='tutorial',frIndex=0,frAnswers={genres:[],mood:'',discover:50,quality:'Balanced',podcasts:'Yes please'};
function frStart(){ if(localStorage.getItem('relax.tutorial_done_v2'))return; frStage='tutorial'; frIndex=0; const el=document.getElementById('firstRun'); if(el)el.hidden=false; frRender(); }
function frIsSel(q,o){ return q.type==='multi' ? frAnswers[q.id].includes(o) : frAnswers[q.id]===o; }
function frPick(id,opt){ const q=FR_QUIZ[frIndex]; if(q.type==='multi'){ const arr=frAnswers[id]; const i=arr.indexOf(opt); if(i>=0)arr.splice(i,1); else arr.push(opt); } else frAnswers[id]=opt; frRender(); }
function frRender(){
  const body=document.getElementById('frBody'),kicker=document.getElementById('frKicker'),dots=document.getElementById('frDots'),back=document.getElementById('frBack'),next=document.getElementById('frNext');
  if(!body)return;
  if(frStage==='tutorial'){
    const s=FR_TUTORIAL[frIndex];
    kicker.textContent='Welcome to Relax — quick tour ('+(frIndex+1)+' of '+FR_TUTORIAL.length+')';
    body.innerHTML=`<div class="fr-icon">${icon(s.icon,34)}</div><div class="fr-title" id="frTitle">${esc(s.title)}</div><p class="fr-bodytext">${esc(s.body)}</p>`;
    dots.textContent=(frIndex+1)+' / '+FR_TUTORIAL.length;
    back.style.visibility=frIndex?'visible':'hidden';
    next.textContent=frIndex===FR_TUTORIAL.length-1?'Start taste quiz':'Next';
  }else{
    const q=FR_QUIZ[frIndex];
    kicker.textContent='Optional: your taste ('+(frIndex+1)+' of '+FR_QUIZ.length+')';
    let inner=`<div class="fr-title" id="frTitle">${esc(q.title)}</div>`;
    if(q.type==='range'){
      inner+=`<p class="fr-bodytext">Mostly familiar songs &nbsp;·&nbsp; mostly new discoveries</p><input type="range" min="0" max="100" value="${frAnswers.discover}" oninput="frAnswers.discover=+this.value" aria-label="Familiar to discover"><div class="row" style="justify-content:space-between"><span class="muted small">Familiar</span><span class="muted small">Discover</span></div>`;
    }else{
      inner+='<div class="chips">'+q.options.map(o=>`<button class="chip fr-opt ${frIsSel(q,o)?'on':''}" onclick="frPick('${q.id}','${esc(o)}')">${esc(o)}</button>`).join('')+'</div>';
    }
    inner+=`<p class="muted small" style="margin-top:10px">${esc(q.hint)}</p>`;
    body.innerHTML=inner;
    dots.textContent=(frIndex+1)+' / '+FR_QUIZ.length;
    back.style.visibility=frIndex?'visible':'hidden';
    next.textContent=frIndex===FR_QUIZ.length-1?'Finish':'Next';
  }
}
function frNext(){
  if(frStage==='tutorial'){
    if(frIndex<FR_TUTORIAL.length-1){ frIndex++; frRender(); }
    else { frStage='quiz'; frIndex=0; frRender(); }
  }else{
    if(frIndex<FR_QUIZ.length-1){ frIndex++; frRender(); }
    else finishFirstRun(true);
  }
}
function frBack(){
  if(frIndex>0){ frIndex--; frRender(); }
  else if(frStage==='quiz'){ frStage='tutorial'; frIndex=FR_TUTORIAL.length-1; frRender(); }
}
function frSkipStep(){
  if(frStage==='tutorial'){ frStage='quiz'; frIndex=0; frRender(); }
  else finishFirstRun(false);
}
async function applyQuizAnswers(){
  try{
    const d=(frAnswers.discover||50)/100;
    const W={recency:+(1.4-d*1.1).toFixed(2),frequency:+(1.2-d*0.8).toFixed(2),like:1.5,skip:1.2,artist_affinity:1,genre_affinity:0.7,time_of_day:0.5,session_momentum:+(0.8-d*0.3).toFixed(2),no_ad_bonus:0.6,quality_bonus:0.3,diversity_penalty:+(0.4+d*1.4).toFixed(2),max_per_artist_window:d>0.66?1:d<0.33?3:2,half_life_secs:d>0.66?86400:604800};
    const moodOv={'Focus':{genre_affinity:1.2,no_ad_bonus:0.8},'Chill & relax':{like:1.9},'Energy':{recency:1.3},'Wind down':{no_ad_bonus:1.2,quality_bonus:0.5},'Discover new':{diversity_penalty:1.8,recency:0.3}}[frAnswers.mood]||{};
    Object.assign(W,moodOv);
    const qual={'Data saver':{preferred_quality:'lossy96',network_mode:'data-saver',reduced_data:'true',max_quality:'false'},'Balanced':{preferred_quality:'lossy320',network_mode:'auto',reduced_data:'false',max_quality:'false'},'Best quality':{preferred_quality:'lossless',network_mode:'wifi-only',reduced_data:'false',max_quality:'true'}}[frAnswers.quality]||{};
    const b=new URLSearchParams();
    for(const k of Object.keys(W))b.set('w_'+k,String(W[k]));
    for(const k of Object.keys(qual))b.set(k,qual[k]);
    await api('/api/settings',{method:'POST',headers:H,body:b.toString()});
    localStorage.setItem('relax.quiz',JSON.stringify(frAnswers));
    notify('Taste saved — For You will tune itself around it. Retune anytime in Settings.');
  }catch(e){}
}
async function finishFirstRun(withQuiz){
  const el=document.getElementById('firstRun'); if(el)el.hidden=true;
  localStorage.setItem('relax.tutorial_done_v2','1'); localStorage.setItem('relax.quiz_done_v2','1');
  if(withQuiz)await applyQuizAnswers();
  await finishOnboarding();
}

// ---------- search ----------
async function archiveDirectSearch(q,limit){
  const words=q.split(/\s+/).filter(Boolean);
  const tries=[q+' AND mediatype:(audio) AND format:(MP3) AND NOT access-restricted-item:true'];
  for(let n=words.length-1;n>=1;n--)tries.push(words.slice(0,n).join(' ')+' AND mediatype:(audio) AND NOT access-restricted-item:true');
  tries.push(q+' AND mediatype:(audio)');
  for(const qq of tries){
    try{ const url='https://archive.org/advancedsearch.php?q='+encodeURIComponent(qq)+'&fl[]=identifier&fl[]=title&fl[]=creator&rows='+limit+'&output=json'; const r=await fetch(url); if(!r.ok)continue; const j=await r.json(); const docs=(j.response&&j.response.docs)||[]; if(docs.length)return docs.map(d=>({id:d.identifier,title:d.title||d.identifier,artist:d.creator||'Unknown',album:'Internet Archive',genre:'',provider:'archive',source:'Internet Archive',ad_free:true,cache_allowed:true,duration_ms:0,isrc:'',art_url:'https://archive.org/services/img/'+encodeURIComponent(d.identifier),best_quality:'lossy320',quality_options:['lossy160','lossy320']})); }catch(e){}
  }
  return [];
}
let lastSearchProv='all',lastSearchQ='',searchOffset=0,searchHasMore=false,artistOffset=30;
async function archiveDirectResolve(id){ try{ const r=await fetch('https://archive.org/metadata/'+encodeURIComponent(id)); if(!r.ok)return ''; const j=await r.json(); const files=Array.isArray(j.files)?j.files:[]; for(const ext of ['.mp3','.ogg','.oga','.opus','.m4a','.aac','.flac','.wav']){ const f=files.find(x=>String((x&&x.name)||'').toLowerCase().endsWith(ext)&&!String(x.name).includes('_spectrogram')); if(f)return 'https://archive.org/download/'+encodeURIComponent(id)+'/'+String(f.name).split('/').map(encodeURIComponent).join('/'); } return ''; }catch(e){ return ''; } }
async function search(){ const qRaw=$('#q').value.trim(); const prov=($('#qProvider')&&$('#qProvider').value)||'all'; const q=qRaw||(prov==='archive'?'music':prov==='podcast'?'comedy':''); if(await handlePasteLink(qRaw))return; lastSearchProv=prov; lastSearchQ=q; go('search'); const resEl=$('#results'); if(resEl)resEl.innerHTML='<p class="muted">Searching…</p>'; const btn=$('#searchBtn'); if(btn)btn.disabled=true;
  try{
    const fetchQ=(qq)=>prov==='lyrics'
      ? api('/api/search/lyrics?q='+encodeURIComponent(qq)+'&limit=30',{signal:signalTimeout(45000)})
      : api('/api/search?q='+encodeURIComponent(qq)+'&limit=30'+(prov&&prov!=='all'?'&provider='+encodeURIComponent(prov):''),{signal:signalTimeout(45000)});
    // Long lyric-like queries in All-sources also run lyrics identification in parallel.
    const qWords=q.split(/\s+/).filter(Boolean);
    const lyricsPromise=(prov==='all'&&qWords.length>=5)
      ? api('/api/search/lyrics?q='+encodeURIComponent(q)+'&limit=12',{signal:signalTimeout(20000)})
      : Promise.resolve([]);
    const lyrBounded=Promise.race([lyricsPromise,new Promise(res=>setTimeout(()=>res([]),4000))]);
    const [mainList, lyrList]=await Promise.all([fetchQ(q),lyrBounded]);
    let list=mainList;
    let lyricsNote='';
    if(Array.isArray(lyrList)&&lyrList.length){
      const seen0=new Set((Array.isArray(list)?list:[]).map(t=>t.provider+'\u0000'+t.id));
      const merged=[]; for(const t of lyrList){ const k=t.provider+'\u0000'+t.id; if(!seen0.has(k)){ merged.push(t); seen0.add(k); } }
      if(merged.length){ list=[...merged,...(Array.isArray(list)?list:[])]; lyricsNote='Top result(s) found by lyrics. '; }
    }
    if(!Array.isArray(list)){ const fb=(prov==='archive'||prov==='all')?await archiveDirectSearch(q,30):[]; if(fb.length){ list=fb; } else { notify('Search failed or that source is unavailable. Check your connection and try again.',false); list=[]; } }
    let usedQ=q;
    if(Array.isArray(list)){
      // Smart related results: exact multi-word queries often match nothing ("vampire miku lofi").
      // Progressively drop trailing words and merge what comes back, so you still get relevant songs.
      const words=q.split(/\s+/).filter(Boolean);
      for(let n=words.length-1;n>=1&&list.length<3&&prov!=='lyrics';n--){
        const rq=words.slice(0,n).join(' ');
        const r2=await fetchQ(rq);
        if(Array.isArray(r2)&&r2.length){ const seen=new Set(list.map(t=>t.provider+'\u0000'+t.id)); for(const t of r2){ const k=t.provider+'\u0000'+t.id; if(!seen.has(k)){ list.push(t); seen.add(k); } } usedQ=rq; break; }
      }
    }
    searchCache=Array.isArray(list)?list:[];
    searchOffset=Array.isArray(list)?list.length:0;searchHasMore=Array.isArray(list)&&list.length>=30;
    const note=document.getElementById('searchNote'); if(note)note.textContent=lyricsNote+(usedQ!==q?`Showing related results for "${usedQ}" — exact "${q}" had few matches.`:'');
    fillProviderFilter(); renderSearch();
    { let _pf=0; for(const t of (Array.isArray(list)?list:[])){ if((t.provider==='soundcloud'||t.provider==='archive')&&_pf<3){ prefetchTrack(t); _pf++; } } }
  }
  finally{ if(btn)btn.disabled=false; } }
function fillFilters(){
  const counts=(key)=>{ const m=new Map(); for(const t of searchCache){ const v=String(t[key]||'').trim(); if(v)m.set(v,(m.get(v)||0)+1); } return [...m.entries()].sort((a,b)=>a[0].localeCompare(b[0])); };
  const fill=(id,vals,label)=>{ const sel=document.getElementById(id); if(!sel)return; sel.innerHTML=`<option value="all">${label}</option>`+vals.map(([v,c])=>`<option value="${esc(v)}">${esc(v)} (${c})</option>`).join(''); };
  fill('fProvider',counts('provider'),'All providers');
  fill('fGenre',counts('genre'),'All genres');
  fill('fAuthor',counts('artist'),'All authors');
}
function fillProviderFilter(){ fillFilters(); }
function emptySearchMsg(){
  if(lastSearchProv==='lyrics')return `No song could be identified from those lyrics ("${esc(lastSearchQ)}"). Try a longer or exact lyric line, or switch the source back to All sources.`;
  if(lastSearchProv==='archive')return `No Archive matches for "${esc(lastSearchQ)}". Try fewer words (just the song title), or try Podcasts or YouTube Music.`;
  if(lastSearchProv==='podcast')return `No podcast episodes match "${esc(lastSearchQ)}". Try a show name or a topic, or try Internet Archive for music.`;
  if(lastSearchProv==='ytmusic')return `No YouTube Music results for "${esc(lastSearchQ)}". Add a free YouTube Data API key in Settings → Connections → YouTube Music, or paste a YouTube Music link above — links need no key.`;
  return 'No results in this source. Try choosing <b>Internet Archive (free legal)</b> in the search bar for real public-domain / Creative Commons music, <b>Podcasts</b> for episodes, or <b>YouTube Music</b>.';
}
function clearSearch(){
  const q=document.getElementById('q'); if(q)q.value='';
  lastSearchQ=''; searchCache=[]; searchOffset=0; searchHasMore=false;
  const results=document.getElementById('results'); if(results)results.innerHTML='';
  const note=document.getElementById('searchNote'); if(note)note.textContent='';
  const lm=document.getElementById('loadMoreBtn'); if(lm){ lm.hidden=true; lm.disabled=false; }
  try{ renderSearch(); }catch(e){}
  const empty=document.getElementById('results'); if(empty)empty.innerHTML='';
  if(q)q.focus();
}
function renderSearch(){
  const pf=$('#fProvider').value, gf=$('#fGenre')?$('#fGenre').value:'all', af=$('#fAuthor')?$('#fAuthor').value:'all', ad=$('#fAdFree').checked, hq=$('#fQuality').checked;
  let list=searchCache.filter(t=>(pf==='all'||t.provider===pf)&&(gf==='all'||t.genre===gf)&&(af==='all'||t.artist===af)&&(!ad||t.ad_free)&&(!hq||(t.best_quality==='lossless'||t.best_quality==='hires'||t.best_quality==='lossy320')));
  const sortMode=$('#fSort')?$('#fSort').value:'smart';
  if(sortMode==='title')list.sort((a,b)=>String(a.title).localeCompare(String(b.title)));
  else if(sortMode==='author')list.sort((a,b)=>String(a.artist).localeCompare(String(b.artist))||String(a.title).localeCompare(String(b.title)));
  else if(sortMode==='longest')list.sort((a,b)=>(b.duration_ms||0)-(a.duration_ms||0));
  else if(sortMode==='shortest')list.sort((a,b)=>(a.duration_ms||0)-(b.duration_ms||0));
  $('#results').innerHTML=list.length?list.map(trackItem).join(''):`<p class="muted">${emptySearchMsg()}</p>`;
  wireItems($('#results'),list);
  const lm=$('#loadMoreBtn'); if(lm)lm.hidden=!searchHasMore;
}
async function loadMoreSearch(){
  const btn=$('#loadMoreBtn'); if(btn)btn.disabled=true;
  try{
    const prov=lastSearchProv,q=lastSearchQ;
    const url=prov==='lyrics'
      ? '/api/search/lyrics?q='+encodeURIComponent(q)+'&limit=30&offset='+searchOffset
      : '/api/search?q='+encodeURIComponent(q)+'&limit=30&offset='+searchOffset+(prov&&prov!=='all'?'&provider='+encodeURIComponent(prov):'');
    const more=await api(url,{signal:signalTimeout(45000)});
    if(Array.isArray(more)&&more.length){
      const seen=new Set(searchCache.map(t=>t.provider+'\u0000'+t.id));
      for(const t of more){ const k=t.provider+'\u0000'+t.id; if(!seen.has(k)){ searchCache.push(t); seen.add(k); } }
      searchOffset+=more.length;
      searchHasMore=more.length>=30;
      renderSearch();
    } else searchHasMore=false;
  }catch(e){}
  finally{ if(btn){ btn.disabled=false; btn.hidden=!searchHasMore; } }
}
function coverFor(t){ if(!t)return ''; if(t.art_url)return t.art_url; if(t.provider==='archive'&&t.id)return 'https://archive.org/services/img/'+encodeURIComponent(t.id); return ''; }
function artHtml(t){ const c=coverFor(t); return `<div class="art">${c?`<img class="cover" src="${esc(c)}" alt="" loading="lazy" referrerpolicy="no-referrer" onerror="this.remove()">`:''}<span data-icon="music"></span></div>`; }
function fmtCount(n){ n=+n||0; if(n>=1e9)return (n/1e9).toFixed(1).replace(/\.0$/,'')+'B'; if(n>=1e6)return (n/1e6).toFixed(1).replace(/\.0$/,'')+'M'; if(n>=1e3)return (n/1e3).toFixed(1).replace(/\.0$/,'')+'K'; return ''+n; }
function externalUrlFor(t){
  if(!t)return '';
  if(t.source_url)return t.source_url;
  const p=String(t.provider||'').toLowerCase(), id=String(t.id||'').trim();
  if(!id)return '';
  const http=/^https?:\/\//i.test(id);
  if(p==='ytmusic')return http?id:'https://music.youtube.com/watch?v='+encodeURIComponent(id);
  if(p==='spotify'){
    if(http)return id;
    const m=id.match(/^spotify:(track|album|playlist|episode|artist):([A-Za-z0-9]+)$/);
    if(m)return 'https://open.spotify.com/'+m[1]+'/'+m[2];
    return /^[A-Za-z0-9]+$/.test(id)?'https://open.spotify.com/track/'+id:'';
  }
  if(p==='soundcloud'){
    if(http)return id;
    return /^\d+$/.test(id)?'https://w.soundcloud.com/player/?url='+encodeURIComponent('https://api.soundcloud.com/tracks/'+id):'';
  }
  if(p==='archive')return 'https://archive.org/details/'+encodeURIComponent(id);
  if(p==='podcast')return http?id:'';
  return '';
}
function openSongUrl(url){
  if(!url)return false;
  try{ const a=document.createElement('a'); a.href=url; a.target='_blank'; a.rel='noopener noreferrer'; a.style.display='none'; document.body.appendChild(a); a.click(); a.remove(); return true; }catch(e){}
  return false;
}
function openTrack(t){
  if(!t){ notify('Pick a song first.',false); return; }
  const url=externalUrlFor(t);
  if(!url){ notify('No external page for this source — it plays only inside Relax.',false); return; }
  if(!openSongUrl(url))notify('Could not open the song page. Allow pop-ups for Relax and try again.',false);
}
function openCurrentSong(){ const t=queue[index]; if(!t){ notify('Play or pick a song first.',false); return; } openTrack(t); }
function shareBase(){ return String((settings&&settings.share_base)||'https://relax-tm.vercel.app/'); }
function b64urlEncode(str){ const bytes=new TextEncoder().encode(str); let bin=''; bytes.forEach(b=>{bin+=String.fromCharCode(b);}); return btoa(bin).replace(/\+/g,'-').replace(/\//g,'_').replace(/=+$/,''); }
function b64urlDecode(s){ s=String(s||'').replace(/-/g,'+').replace(/_/g,'/'); while(s.length%4)s+='='; const bin=atob(s); const bytes=new Uint8Array(bin.length); for(let i=0;i<bin.length;i++)bytes[i]=bin.charCodeAt(i); return new TextDecoder().decode(bytes); }
function sharePayloadFor(t){ return b64urlEncode(JSON.stringify({v:1,provider:t.provider||'demo',id:t.id||'',title:t.title||'',artist:t.artist||'',album:t.album||'',genre:t.genre||'',source:t.source||'',duration_ms:t.duration_ms||0,ad_free:!!t.ad_free,cache_allowed:!!t.cache_allowed,isrc:t.isrc||'',art_url:t.art_url||''})); }
function shareUrlFor(t){ const base=shareBase(); const sep=base.includes('?')?(/[?&]$/.test(base)?'':'&'):'?'; return base+sep+'track='+sharePayloadFor(t); }
async function copyText(text){
  try{ if(navigator.clipboard&&navigator.clipboard.writeText){ await navigator.clipboard.writeText(text); return true; } }catch(e){}
  try{ const ta=document.createElement('textarea'); ta.value=text; ta.setAttribute('readonly',''); ta.style.position='fixed'; ta.style.left='-9999px'; document.body.appendChild(ta); ta.select(); const ok=document.execCommand('copy'); ta.remove(); return ok; }catch(e){ return false; }
}
async function shareTrack(t){
  if(!t){ notify('Pick a song first.',false); return; }
  const url=shareUrlFor(t), title=t.title||'Song', artist=t.artist||'';
  if(navigator.share){
    try{ await navigator.share({title:'Relax — '+title,text:artist?(title+' — '+artist):title,url}); return; }
    catch(e){ if(e&&e.name==='AbortError')return; }
  }
  if(await copyText(url))notify('Relax link copied — paste it anywhere.');
  else notify('Could not copy the link. Link: '+url,false);
}
function shareCurrent(){ const t=queue[index]; if(!t){ notify('Play or pick a song first.',false); return; } shareTrack(t); }
function parseSharePayload(payload){
  try{
    let p=String(payload||''); try{ p=decodeURIComponent(p); }catch(e){}
    const o=JSON.parse(b64urlDecode(p)); if(!o||typeof o!=='object')return null;
    const provider=String(o.provider||'').toLowerCase();
    if(!['ytmusic','spotify','soundcloud','archive','podcast','radio','local','demo','amazon','generic'].includes(provider))return null;
    const id=String(o.id||'').slice(0,2048), title=String(o.title||'').slice(0,300);
    if(!id.trim()&&!title.trim())return null;
    const art=/^https?:\/\//i.test(String(o.art_url||''))?String(o.art_url):'';
    return norm({id,title,artist:String(o.artist||'').slice(0,300),album:String(o.album||'').slice(0,300),genre:String(o.genre||'').slice(0,120),provider,source:String(o.source||provider).slice(0,120),ad_free:!!o.ad_free,cache_allowed:!!o.cache_allowed,duration_ms:+o.duration_ms||0,isrc:String(o.isrc||'').slice(0,32),art_url:art});
  }catch(e){ return null; }
}
function sharePayloadFromLocation(){
  const read=(s)=>{ try{ return new URLSearchParams(s).get('track'); }catch(e){ return null; } };
  const q=read(location.search); if(q)return q;
  const h=String(location.hash||'').replace(/^#/,''); if(!h)return null;
  const qi=h.indexOf('?'); const p=read(qi>=0?h.slice(qi+1):h); if(p)return p;
  const m=h.match(/(?:^|&)track=([^&]+)/); return m?m[1]:null;
}
let lastHandledShare='';
async function handleSharedLink(payload){
  if(!payload||payload===lastHandledShare)return;
  lastHandledShare=payload;
  const t=parseSharePayload(payload);
  if(!t){ notify('This Relax link is invalid or incomplete.',false); return; }
  try{ history.replaceState(null,'',location.pathname); }catch(e){}
  if(t.provider==='local'){ notify('This link points to a local file on the device that shared it. Local files cannot travel in a link.',false); return; }
  notify('Shared song: '+(t.title||t.artist||'opening…'));
  await playTrack(t);
}
function trackItem(t){
  const canOpen=!!externalUrlFor(t);
  return `<div class="item">
    ${artHtml(t)}<div class="meta"><div class="t">${esc(t.title)}</div><div class="a">${t.artist?artistLinkHtml(t.artist):'Unknown artist'} · ${esc(t.source||t.provider)}</div></div>
    <span class="badge">${esc((t.best_quality||'').toUpperCase())}</span>${t.popularity?`<span class="badge" title="Popularity (views / plays / downloads)">${fmtCount(t.popularity)}</span>`:''}<span class="badge">${t.ad_free?'no-ad':'see terms'}</span>
    <button class="primary" data-play>Play</button><button class="ghost" data-add title="Add to queue"><span data-icon="plus"></span></button><button class="ghost" data-open title="${canOpen?'Open song page in a new tab':'No external page for this source'}" aria-label="Open song"${canOpen?'':' disabled'}><span data-icon="openExternal"></span></button><button class="ghost" data-share title="Share song (Relax link)" aria-label="Share song"><span data-icon="share"></span></button><button class="ghost" data-dl title="Download (free; only what you're licensed to keep)"><span data-icon="download"></span></button></div>`;
}
function wireItems(root,list){
  root.querySelectorAll('.item').forEach((el,i)=>{ const b=el.querySelector('[data-play]'),a=el.querySelector('[data-add]'),o=el.querySelector('[data-open]'),s=el.querySelector('[data-share]'),d=el.querySelector('[data-dl]');
    if(b)b.onclick=()=>playTrack(list[i]); if(a)a.onclick=()=>addToQueue(list[i]); if(o)o.onclick=()=>openTrack(list[i]); if(s)s.onclick=()=>shareTrack(list[i]); if(d)d.onclick=()=>downloadTrack(list[i]);
    el.onmouseenter=()=>prefetchSoon(list[i]); el.onmouseleave=()=>clearTimeout(prefetchTimer); el.addEventListener('touchstart',()=>prefetchTrack(list[i]),{passive:true}); if(b)b.addEventListener('focus',()=>prefetchTrack(list[i])); });
}

// ---------- Artist profiles (click any artist name) ----------
function artistLinkHtml(name){ if(artistKey(name)==='unknown')return esc(name); return `<button type="button" class="artist-link" data-artist="${esc(name)}" title="View ${esc(name)} profile">${esc(name)}</button>`; }
let artistTracks=[];
function artistKey(s){ return String(s||'').toLowerCase().split(/feat\.|ft\./)[0].split(/[^a-z0-9]+/).filter(Boolean).join(' '); }
function sameArtist(a,b){
  const ka=artistKey(a),kb=artistKey(b);
  if(!ka||!kb||ka==='unknown'||kb==='unknown')return false;
  if(ka===kb)return true;
  const ta=new Set(ka.split(' ')),tb=new Set(kb.split(' '));
  let inter=0; ta.forEach(w=>{ if(tb.has(w))inter++; });
  return inter>=Math.min(ta.size,tb.size);
}
function renderArtistTracks(){
  const listEl=document.getElementById('artistTracks'); if(!listEl)return;
  const sources=[...new Set(artistTracks.map(t=>t.source||t.provider).filter(Boolean))];
  const meta=document.getElementById('artistMeta');
  if(meta)meta.textContent=artistTracks.length?`${artistTracks.length} tracks · ${sources.join(', ')}`:'No tracks found for this artist yet.';
  listEl.innerHTML=artistTracks.length?artistTracks.map(trackItem).join(''):'<p class="muted">No playable tracks found for this artist right now. Try the external profile links above.</p>';
  wireItems(listEl,artistTracks);
  const pa=document.getElementById('artistPlayAll');
  if(pa){ pa.disabled=!artistTracks.length; pa.onclick=()=>{ if(!artistTracks.length)return; const start=queue.length; artistTracks.forEach(t=>queue.push(t)); index=start; renderQueue(); playQueueAt(index); }; }
}
async function openArtist(name){
  const clean=String(name||'').trim(); if(!clean)return;
  if(artistKey(clean)==='unknown'){ notify('This artist is listed as Unknown — no profile available.',false); return; }
  const panel=document.getElementById('artistPanel'); if(!panel)return;
  document.getElementById('artistName').textContent=clean;
  document.getElementById('artistAvatar').textContent=(clean[0]||'?').toUpperCase();
  const q=encodeURIComponent(clean);
  document.getElementById('artistLinks').innerHTML=[['Spotify','https://open.spotify.com/search/'+q],['SoundCloud','https://soundcloud.com/search?q='+q],['YouTube Music','https://music.youtube.com/search?q='+q],['Wikipedia','https://en.wikipedia.org/w/index.php?search='+q]].map(([label,url])=>`<a class="chip" href="${url}" target="_blank" rel="noopener">${label} ↗</a>`).join('');
  artistOffset=30; const amb=document.getElementById('artistMore'); if(amb)amb.hidden=false;
  panel.hidden=false; syncFollowBtn();
  const seen=new Set(); artistTracks=[];
  const addTracks=(arr)=>{ for(const t of arr||[]){ const k=t.provider+'\u0000'+t.id; if(!seen.has(k)){ seen.add(k); artistTracks.push(t); } } };
  addTracks([...searchCache,...queue].filter(t=>sameArtist(t.artist,clean)));
  renderArtistTracks();
  try{
    const remote=await api('/api/search?q='+encodeURIComponent(clean)+'&limit=30',{signal:signalTimeout(45000)});
    if(Array.isArray(remote)){
      const filtered=remote.filter(t=>sameArtist(t.artist,clean));
      if(filtered.length)addTracks(filtered);
      else if(!artistTracks.length)addTracks(remote.slice(0,12));
    }
  }catch(e){}
  renderArtistTracks();
}
async function loadMoreArtist(){
  const name=document.getElementById('artistName')?.textContent||''; if(!name)return;
  const btn=document.getElementById('artistMore'); if(btn)btn.disabled=true;
  try{
    const more=await api('/api/search?q='+encodeURIComponent(name)+'&limit=30&offset='+artistOffset,{signal:signalTimeout(45000)});
    if(Array.isArray(more)&&more.length){
      artistOffset+=more.length;
      const seen=new Set(artistTracks.map(t=>t.provider+'\u0000'+t.id));
      const filtered=more.filter(t=>sameArtist(t.artist,name));
      const beforeCount=artistTracks.length;
      for(const t of filtered){ const k=t.provider+'\u0000'+t.id; if(!seen.has(k)){ seen.add(k); artistTracks.push(t); } }
      if(artistTracks.length===beforeCount){
        // Page had no new exact-artist tracks — fall back to related songs from the page.
        for(const t of more){ const k=t.provider+'\u0000'+t.id; if(!seen.has(k)){ seen.add(k); artistTracks.push(t); } }
      }
      renderArtistTracks();
      if(more.length<30&&btn)btn.hidden=true;
    } else if(btn)btn.hidden=true;
  }catch(e){}
  finally{ if(btn)btn.disabled=false; }
}
async function loadFollows(){ try{ const d=await api('/api/follows'); followedArtists=new Set((Array.isArray(d)?d:[]).map(x=>String(x).toLowerCase())); syncFollowBtn(); }catch(e){} }
function syncFollowBtn(){ const name=(document.getElementById('artistName')?.textContent||'').trim(); const b=document.getElementById('artistFollowBtn'); if(!b)return; const on=followedArtists.has(name.toLowerCase()); b.textContent=on?'Following ✓':'Follow'; b.className=on?'ghost':'primary'; b.setAttribute('aria-pressed',on?'true':'false'); }
async function toggleFollowArtist(){ const name=(document.getElementById('artistName')?.textContent||'').trim(); if(!name)return; const on=!followedArtists.has(name.toLowerCase()); const r=await api('/api/follow',{method:'POST',headers:H,body:form({artist:name,on:String(on)})}); if(r&&r.ok){ if(on)followedArtists.add(name.toLowerCase()); else followedArtists.delete(name.toLowerCase()); syncFollowBtn(); notify(on?('Following '+name+' — SmartRank will favor their songs.'):('Unfollowed '+name+'.')); loadForYou('foryou'); } else notify((r&&r.error)||'Could not update follow.',false); }
function closeArtist(){ const p=document.getElementById('artistPanel'); if(p)p.hidden=true; }
document.addEventListener('click',e=>{ const b=e.target.closest?e.target.closest('.artist-link'):null; if(b){ e.preventDefault(); e.stopPropagation(); openArtist(b.dataset.artist||b.textContent); } });

// ---------- SmartRank ----------
function fyTile(r){ const t=r.track,why=(r.reasons||[]).slice(0,3).join(' · '); return `<div class="tile">${artHtml(t)}<div class="t">${esc(t.title)}</div><div class="a">${t.artist?artistLinkHtml(t.artist):''}</div><div class="small" style="color:var(--accent2);margin-top:4px">${esc(why)}</div></div>`; }
function fyKey(r){ const t=(r&&r.track)||{}; const isrc=String(t.isrc||'').trim().toUpperCase(); if(isrc)return 'isrc:'+isrc; const norm=s=>String(s||'').toLowerCase().replace(/[^a-z0-9]+/g,' ').replace(/\s+/g,' ').trim(); return norm(t.title)+'|'+norm(t.artist); }
function quizGenresParam(){ try{ const qz=JSON.parse(localStorage.getItem('relax.quiz')||'{}'); const gs=(qz.genres||[]).map(g=>String(g).toLowerCase()).filter(Boolean).slice(0,5); return gs.length?'&genres='+encodeURIComponent(gs.join(',')):''; }catch(e){ return ''; } }
async function loadForYou(target){
  const FY_PAGE=12;
  const data=await api('/api/recommend?limit='+FY_PAGE+quizGenresParam(),{signal:signalTimeout(20000)}); const list=Array.isArray(data)?data:[]; const el=document.getElementById(''+target);if(!el)return;
  window.__fyOffset=window.__fyOffset||{}; window.__fySeen=window.__fySeen||{};
  if(!list.length){el.innerHTML=`<p class="muted">Play a few songs and like/skip to train SmartRank.</p>`;return;}
  // The server owns ranking and diversity. The client preserves that order
  // exactly; it only removes an accidental duplicate of the same recording.
  const seen=new Set(),final=[];
  for(const r of list){ const key=fyKey(r); if(!key||seen.has(key))continue; seen.add(key); final.push(r); }
  window.__fyOffset[target]=list.length;
  window.__fySeen[target]=seen;
  el._fyTracks=final.map(r=>r.track);
  el.innerHTML=final.map(fyTile).join('')+(list.length>=FY_PAGE?`<div class="row" style="margin-top:10px"><button class="ghost" data-fymore="${target}">Load more recommendations</button></div>`:'');
  el.querySelectorAll('.tile').forEach((tile,i)=>{ tile.onclick=()=>playTrack(el._fyTracks[i]); tile.onmouseenter=()=>prefetchSoon(el._fyTracks[i]); tile.onmouseleave=()=>clearTimeout(prefetchTimer); });
  const mb=el.querySelector('[data-fymore]'); if(mb)mb.onclick=()=>loadMoreForYou(target);
}
async function loadMoreForYou(target){
  const FY_PAGE=12;
  const el=document.getElementById(''+target); if(!el)return;
  const btn=el.querySelector('[data-fymore]'); if(btn)btn.disabled=true;
  const off=(window.__fyOffset&&window.__fyOffset[target])||FY_PAGE;
  try{
    const data=await api('/api/recommend?limit='+FY_PAGE+'&offset='+off+quizGenresParam(),{signal:signalTimeout(20000)}); const list=Array.isArray(data)?data:[];
    if(!list.length){ if(btn)btn.remove(); return; }
    // Advance by the server page size, not by what survived client-side
    // de-duplication, so a filtered duplicate cannot desync later pages.
    window.__fyOffset[target]=off+list.length;
    const seen=window.__fySeen[target]||new Set();
    const fresh=list.filter(r=>{ const key=fyKey(r); if(!r.track||!key||seen.has(key))return false; seen.add(key); return true; });
    window.__fySeen[target]=seen;
    el._fyTracks=el._fyTracks||[];
    const start=el._fyTracks.length;
    fresh.forEach(r=>el._fyTracks.push(r.track));
    const moreBtn=el.querySelector('[data-fymore]');
    if(moreBtn)moreBtn.insertAdjacentHTML('beforebegin',fresh.map(fyTile).join(''));
    else el.insertAdjacentHTML('beforeend',fresh.map(fyTile).join(''));
    const tiles=el.querySelectorAll('.tile');
    tiles.forEach((tile,i)=>{ if(i>=start){ tile.onclick=()=>playTrack(el._fyTracks[i]); tile.onmouseenter=()=>prefetchSoon(el._fyTracks[i]); tile.onmouseleave=()=>clearTimeout(prefetchTimer); } });
    if(list.length<FY_PAGE&&btn)btn.remove();
  }catch(e){}
  finally{ if(btn)btn.disabled=false; }
}
async function loadProviders(){ const ps=await api('/api/providers');const el=$('#providers');if(!el)return;el.innerHTML=(Array.isArray(ps)?ps:[]).filter(p=>p.id!=='demo').map(p=>`<span class="chip">${esc(p.name)} <span class="muted small">${p.ad_free?'no-ad':'see terms'}${p.cache_allowed?' · cache':''}</span></span>`).join(''); }

// ---------- Web Audio graph (EQ + balance + volume) ----------
function ensureGraph(){
  if(actx)return;
  try{
    actx=new (window.AudioContext||window.webkitAudioContext)();
    srcNode=actx.createMediaElementSource(audio());
    eq.bass=actx.createBiquadFilter();eq.bass.type='lowshelf';eq.bass.frequency.value=200;
    eq.mid=actx.createBiquadFilter();eq.mid.type='peaking';eq.mid.frequency.value=1000;eq.mid.Q.value=1;
    eq.treble=actx.createBiquadFilter();eq.treble.type='highshelf';eq.treble.frequency.value=3000;
    gainNode=actx.createGain();gainNode.gain.value=muted?0:1;
    eq.pan=actx.createStereoPanner?actx.createStereoPanner():null;
    analyser=actx.createAnalyser();
    srcNode.connect(eq.bass);eq.bass.connect(eq.mid);eq.mid.connect(eq.treble);eq.treble.connect(eq.pan||gainNode);if(eq.pan)eq.pan.connect(gainNode);gainNode.connect(analyser);analyser.connect(actx.destination);
    // apply current EQ (values are restored from this device's saved sound prefs)
    loadSoundPrefs();
  }catch(e){actx=null;}
}
const EQ_BANDS=['bass','mid','treble'];
function storedEQ(band){ const v=parseFloat(localStorage.getItem('relax.eq_'+band)); return isNaN(v)?0:v; }
function loadSoundPrefs(){
  EQ_BANDS.forEach(band=>{ const el=document.getElementById('eq'+band.charAt(0).toUpperCase()+band.slice(1)); if(el)el.value=String(storedEQ(band)); });
  const bal=document.getElementById('eqBalance'); const bv=parseFloat(localStorage.getItem('relax.balance')); if(bal)bal.value=String(isNaN(bv)?0:bv);
  if(actx){ EQ_BANDS.forEach(band=>setEQ(band,storedEQ(band))); setBalance(isNaN(bv)?0:bv); }
}
function setEQ(band,db){ const v=parseFloat(db)||0; if(eq[band])eq[band].gain.value=v; try{localStorage.setItem('relax.eq_'+band,String(v));}catch(e){} }
function setBalance(v){ const val=Math.max(-1,Math.min(1,parseFloat(v)||0)); if(eq.pan)eq.pan.pan.value=val; try{localStorage.setItem('relax.balance',String(val));}catch(e){} }
function applyRate(){ const r=speed; audio().playbackRate=r; if(embedActive&&embedKind==='youtube'){ try{ document.getElementById('embedFrame')?.contentWindow.postMessage(JSON.stringify({event:'command',func:'setPlaybackRate',args:[r]}),'*'); }catch(e){} } }
function resetSound(){ ['eqBass','eqMid','eqTreble'].forEach(id=>{ const el=document.getElementById(id); if(el)el.value=0; }); setEQ('bass',0); setEQ('mid',0); setEQ('treble',0); const b=document.getElementById('eqBalance'); if(b)b.value=0; setBalance(0); }
function setVolume(v){ const vol=parseFloat(v)||0; try{localStorage.setItem('relax.volume',String(vol));}catch(e){} if(embedActive){ try{ const f=document.getElementById('embedFrame'); if(embedKind==='youtube')f.contentWindow.postMessage(JSON.stringify({event:'command',func:'setVolume',args:[Math.round(vol*100)]}),'*'); else if(embedKind==='soundcloud')f.contentWindow.postMessage(JSON.stringify({method:'setVolume',value:Math.round(vol*100)}),'https://w.soundcloud.com'); }catch(e){} } const a=audio();a.volume=vol;if(gainNode&&!muted)gainNode.gain.value=vol; }
function toggleMute(){
  if(embedActive){
    muted=!muted;
    try{
      const f=document.getElementById('embedFrame');
      if(embedKind==='youtube')f.contentWindow.postMessage(JSON.stringify({event:'command',func:muted?'mute':'unMute',args:[]}),'*');
      else if(embedKind==='soundcloud')f.contentWindow.postMessage(JSON.stringify({method:'setVolume',value:muted?0:Math.round((audio().volume||1)*100)}),'https://w.soundcloud.com');
      else if(embedKind==='spotify')embedTogglePlay();
    }catch(e){}
    const b=$('#muteBtn'); b.innerHTML=muted?icon('volumeX'):icon('volume'); b.setAttribute('aria-pressed',muted?'true':'false');
    return;
  }
  muted=!muted;const a=audio();a.muted=muted;if(gainNode)gainNode.gain.value=muted?0:(a.volume||1);const b=$('#muteBtn');b.innerHTML=muted?icon('volumeX'):icon('volume');b.setAttribute('aria-pressed',muted?'true':'false'); }
function setSpeed(v){ speed=Math.min(2,Math.max(0.5,parseFloat(v)||1)); try{localStorage.setItem('relax.speed',String(speed));}catch(e){} applyRate(); }
function resetAudioGraph(close=true){ if(close&&actx){ try{srcNode&&srcNode.disconnect();}catch(e){} try{actx.close();}catch(e){} } actx=null;srcNode=null;gainNode=null;eq={};analyser=null; }
function freshAudioElement(){ const old=audio(); const el=document.createElement('audio'); el.id='audio'; el.preload='metadata'; if(old){ try{old.pause();}catch(e){} } resetAudioGraph(true); if(old)old.replaceWith(el); else document.body.appendChild(el); wireAudioElement(el); return el; }
function playbackPlan(url,t){ let same=true,host=''; try{ const u=new URL(url,location.href); same=u.origin===location.origin; host=u.hostname.toLowerCase(); }catch(e){} const corsOk=same||host.includes('somafm.com')||host.includes('archive.org')||(t&&t.provider==='archive'); return {same,host,corsOk,mode:corsOk?'graph':'direct'}; }
function prepareAudio(url,t){ const plan=playbackPlan(url,t); let a=audio(); const wanted=plan.corsOk&&!plan.same?'anonymous':''; const current=a.getAttribute('crossorigin')||''; if(srcNode&&(plan.mode==='direct'||current!==wanted))a=freshAudioElement();
  if(plan.mode==='direct'){ a.removeAttribute('crossorigin'); }
  else{ if(plan.same)a.removeAttribute('crossorigin'); else a.setAttribute('crossorigin','anonymous'); ensureGraph(); if(actx&&actx.state==='suspended')actx.resume(); }
  return {audio:a,plan}; }
function stopPlayback(resetTitle=true){ stopEmbed(); const a=audio(); if(a){ try{a.pause();}catch(e){} a.removeAttribute('src'); try{a.load();}catch(e){} } playing=false; const pb=$('#playBtn'); if(pb)pb.innerHTML=icon('play'); if(resetTitle){ const nt=$('#npTitle'),na=$('#npArtist'),q=$('#quality'),nimg=document.getElementById('npImg'); if(nt)nt.textContent='Nothing playing'; if(na)na.textContent='Pick a song'; if(q)q.textContent='—'; if(nimg){nimg.hidden=true;nimg.removeAttribute('src');} } clearPresence(); }

// ---------- Discord Rich Presence (server talks to the local Discord desktop app) ----------
let lastPresenceSig='';
function clearPresence(){
  lastPresenceSig='';
  if(settings&&settings.discord_rpc)api('/api/discord/presence',{method:'POST',headers:H,body:form({clear:'1'})}).catch(()=>{});
}
function syncPresence(force=false){
  if(!settings||!settings.discord_rpc)return Promise.resolve();
  const t=queue[index];
  if(!t){ if(force)clearPresence(); return Promise.resolve(); }
  const a=audio();
  const embedded=!!embedActive;
  const durSec=embedded?0:((a&&isFinite(a.duration)&&a.duration>0)?a.duration:(t.duration_ms||0)/1000);
  const posSec=(embedded||!a||!isFinite(a.currentTime))?0:Math.max(0,a.currentTime||0);
  const positionMs=Math.round(posSec*1000), durationMs=Math.round(durSec*1000);
  const sig=[t.provider||'',t.id||'',playing?'1':'0',embedded?'e':'a',Math.floor(positionMs/1000),Math.round(durSec)].join('|');
  if(!force&&sig===lastPresenceSig)return Promise.resolve();
  lastPresenceSig=sig;
  const body=form({id:t.id||'',title:t.title||'',artist:t.artist||'',album:t.album||'',provider:t.provider||'demo',playing:String(!!playing),position_ms:String(positionMs),duration_ms:String(durationMs)});
  return api('/api/discord/presence',{method:'POST',headers:H,body}).then(r=>{ if(r&&r.detail){ const el=document.getElementById('discordStatus'); if(el&&document.body.dataset.view==='settings'){ el.textContent=(r.connected?'Connected to Discord — ':'Discord: ')+r.detail; } } return r; }).catch(()=>null);
}
async function refreshDiscordStatus(){
  const el=document.getElementById('discordStatus'); if(!el)return null;
  try{
    const st=await api('/api/discord/status');
    if(st&&st.detail!==undefined){
      el.textContent=st.enabled?(st.connected?'Connected to Discord.':'Discord: '+st.detail):'Off. Tick the box and add your Discord application Client ID to turn it on.';
      el.style.color=st.enabled&&st.connected?'var(--accent)':'';
    }
    return st;
  }catch(e){ return null; }
}
async function saveDiscordSettings(silent=false){
  const en=!!document.getElementById('s_discord_rpc')?.checked;
  const cid=(document.getElementById('s_discord_client_id')?.value||'').trim();
  const r=await api('/api/settings',{method:'POST',headers:H,body:form({discord_rpc:String(en),discord_client_id:cid})});
  if(r&&r.discord_rpc!==undefined)settings=r;
  if(en&&cid){ syncPresence(true); } else { lastPresenceSig=''; }
  await refreshDiscordStatus();
  if(!silent)notify(en?(cid?'Discord Rich Presence on — it updates as you play.':'Add a Discord application Client ID to connect.'):'Discord Rich Presence off.',en&&!!cid);
  return r;
}
async function testDiscord(){
  const el=document.getElementById('s_discord_rpc'); if(el&&!el.checked)el.checked=true;
  const cid=(document.getElementById('s_discord_client_id')?.value||'').trim();
  await saveDiscordSettings(true);
  if(!cid){ notify('Add your Discord application Client ID first (Developer Portal → New Application → Application ID).',false); return; }
  if(!queue[index]){ notify('Saved. Play a song to show it on Discord.'); return; }
  const r=await syncPresence(true);
  const st=await refreshDiscordStatus();
  const connected=!!(r&&r.connected)||!!(st&&st.connected);
  const detail=(r&&r.detail)||(st&&st.detail)||'';
  notify(connected?'Connected to Discord — the current song is shown.':('Discord: '+detail),connected);
}

// ---------- playback ----------
function fmtTime(s){ s=Math.max(0,Math.floor(s||0));const m=Math.floor(s/60),x=s%60;return m+':'+String(x).padStart(2,'0'); }
function setNowPlaying(t){ $('#npTitle').textContent=t.title||'—'; $('#npArtist').innerHTML=t.artist?artistLinkHtml(t.artist):''; const nimg=document.getElementById('npImg'); const c=coverFor(t); if(nimg){ if(c){ nimg.onerror=()=>{nimg.hidden=true;}; nimg.src=c; nimg.hidden=false; } else { nimg.hidden=true; nimg.removeAttribute('src'); } } syncDlButton(t); if(!document.getElementById('lyricsPanel')?.hidden)fetchLyrics(); warmNext(); }
let embedActive=false,embedKind='',embedPaused=false,lastEmbedSrc='',lastEmbedTitle='';
function embedKindOf(src){ const s=String(src||''); if(s.includes('youtube'))return 'youtube'; if(s.includes('w.soundcloud.com'))return 'soundcloud'; if(s.includes('open.spotify.com/embed'))return 'spotify'; return ''; }
function ytEmbedUrl(id){
  // Standard embed host + explicit origin: the nocookie host and a missing
  // origin intermittently produced YouTube "connection/configuration" errors
  // inside embedded WebViews. The origin must match this page's origin.
  const origin=(location.origin&&location.origin!=='null')?('&origin='+encodeURIComponent(location.origin)):'';
  return 'https://www.youtube.com/embed/'+encodeURIComponent(id)+'?autoplay=1&rel=0&enablejsapi=1&playsinline=1'+origin;
}
function scWidgetUrl(id){ return 'https://w.soundcloud.com/player/?visual=true&url='+encodeURIComponent('https://api.soundcloud.com/tracks/'+id)+'&show_artwork=true&auto_play=true'; }
function openEmbed(src,title){
  const f=document.getElementById('embedFrame'); if(!f||!src)return;
  destroyHls();
  if(src!==lastEmbedSrc)window.__embedRetryAlt=false;
  const a=audio(); if(a&&!a.paused)a.pause(); // instant: stop the <audio> stream right away
  if(f.getAttribute('src')!==src)f.src=src;
  lastEmbedSrc=src; lastEmbedTitle=title||''; embedKind=embedKindOf(src); embedActive=true; embedPaused=false;
  const vb=document.getElementById('vidBtn'); if(vb){ vb.hidden=false; vb.setAttribute('aria-pressed','false'); }
  const pb=$('#playBtn'); if(pb)pb.innerHTML=icon('pause'); playing=true;
  const sk=$('#seek'); if(sk)sk.disabled=true; // seek bar is meaningless for embeds
  const bx=document.getElementById('embedBox'); if(bx)bx.classList.remove('watch'); // embeds never show unless the user asks to watch
  if(embedKind==='soundcloud')ensureScApi();
  syncPresence(true);
}
// ---------- SoundCloud / HLS session management ----------
// hls.js streams are stateful: signed CDN URLs can expire, a segment fetch can
// fail fatally, or the decoder can hiccup. Keep one session object so playback
// can recover in place (resume at the same timestamp) instead of silently
// stopping, and guard every async callback against a newer track having started.
let hlsSession=null;
function destroyHls(){
  const s=hlsSession; hlsSession=null; if(!s)return;
  try{ if(s.watchdog)clearInterval(s.watchdog); }catch(e){}
  try{ if(s.audio&&s.onTime)s.audio.removeEventListener('timeupdate',s.onTime); }catch(e){}
  try{ if(s.hls)s.hls.destroy(); }catch(e){}
  if(window.__relaxHls===s.hls)window.__relaxHls=null;
}
function stopEmbed(){
  destroyHls();
  const f=document.getElementById('embedFrame'); if(f)f.src='about:blank';
  embedActive=false; embedPaused=false; embedKind='';
  const box=document.getElementById('embedBox'); if(box)box.classList.remove('watch');
  const vb=document.getElementById('vidBtn'); if(vb){ vb.hidden=true; vb.setAttribute('aria-pressed','false'); }
  const sk=$('#seek'); if(sk)sk.disabled=false;
}
function closeEmbed(){ stopEmbed(); }
function toggleVideo(){
  const box=document.getElementById('embedBox'); if(!box||!embedActive)return;
  const on=box.classList.toggle('watch');
  const vb=document.getElementById('vidBtn'); if(vb)vb.setAttribute('aria-pressed',on?'true':'false');
}
function embedTogglePlay(){
  const f=document.getElementById('embedFrame'); if(!f)return;
  if(embedKind==='spotify'){
    if(embedPaused){ openEmbed(lastEmbedSrc,lastEmbedTitle); }
    else { embedPaused=true; f.src='about:blank'; $('#playBtn').innerHTML=icon('play'); playing=false; }
    syncPresence(true);
    return;
  }
  embedPaused=!embedPaused;
  try{
    if(embedKind==='youtube'){ f.contentWindow.postMessage(JSON.stringify({event:'command',func:embedPaused?'pauseVideo':'playVideo',args:[]}),'*'); }
    else if(embedKind==='soundcloud'){ f.contentWindow.postMessage(JSON.stringify({method:embedPaused?'pause':'play'}),'https://w.soundcloud.com'); }
  }catch(e){}
  $('#playBtn').innerHTML=icon(embedPaused?'play':'pause'); playing=!embedPaused;
  syncPresence(true);
}
async function fetchOEmbed(pageUrl){
  const host=(()=>{try{return new URL(pageUrl).hostname.toLowerCase();}catch(e){return '';}})();
  const ep=host.includes('spotify.com')?'https://open.spotify.com/oembed?url='+encodeURIComponent(pageUrl)
    :host.includes('soundcloud.com')?'https://soundcloud.com/oembed?format=json&url='+encodeURIComponent(pageUrl)
    :'https://www.youtube.com/oembed?format=json&url='+encodeURIComponent(pageUrl);
  const r=await fetch(ep); if(!r.ok)throw new Error('oembed '+r.status);
  const j=await r.json(); const m=String(j.html||'').match(/src="([^"]+)"/);
  return {title:j.title||'',author:j.author_name||'',thumb:j.thumbnail_url||'',embed:m?m[1]:''};
}
async function openOEmbed(t){
  // Spotify's oEmbed endpoint is dead/CORS-blocked in browsers — build its official embed URL directly.
  const shost=(()=>{try{return new URL(t.id).hostname.toLowerCase();}catch(e){return '';}})();
  if(shost.includes('spotify.com')){
    const km=String(t.id).match(/open\.spotify\.com\/(track|album|playlist|episode)\/([A-Za-z0-9]+)/);
    if(km){ openEmbed('https://open.spotify.com/embed/'+km[1]+'/'+km[2]+'?utm_source=generator',t.title); return; }
  }
  if(shost.includes('soundcloud.com')&&!t._embed){
    // Instant: the official widget resolves the page URL itself — don't wait for oEmbed.
    openEmbed('https://w.soundcloud.com/player/?visual=true&url='+encodeURIComponent(t.id)+'&show_artwork=true&auto_play=true',t.title);
    fetchOEmbed(t.id).then(meta=>{ if(meta.thumb)t.art_url=meta.thumb; if(meta.title)t.title=meta.title; if(meta.author)t.artist=meta.author; if(meta.embed)t._embed=meta.embed; setNowPlaying(t); }).catch(()=>{});
    return;
  }
  try{
    if(t._embed){ openEmbed(t._embed,t.title); return; }
    const meta=await fetchOEmbed(t.id);
    if(meta.embed){ t._embed=meta.embed; }
    if(meta.thumb){ t.art_url=meta.thumb; }
    if(meta.embed){ openEmbed(meta.embed.includes('w.soundcloud.com')&&!meta.embed.includes('auto_play')?meta.embed+'&auto_play=true':meta.embed,t.title); return; }
    throw new Error('no embed');
  }catch(e){
    const m=String(t.id).match(/open\.spotify\.com\/(?:track|album|playlist|episode)\/([A-Za-z0-9]+)/);
    if(m){ openEmbed('https://open.spotify.com/embed/track/'+m[1]+'?utm_source=generator',t.title); }
    else notify('Could not load that link. Check the URL and your connection.',false);
  }
}
async function handlePasteLink(qRaw){
  let qUrl=qRaw;
  const sm=String(qRaw||'').match(/^spotify:(track|album|playlist|episode):([A-Za-z0-9]+)$/i);
  if(sm)qUrl='https://open.spotify.com/'+sm[1]+'/'+sm[2];
  let u=null; try{ u=new URL(qUrl); }catch(e){ return false; }
  const host=u.hostname.toLowerCase();
  if(host.includes('youtube.com')||host==='youtu.be'){
    const vid=u.searchParams.get('v')||u.pathname.split('/').filter(Boolean).pop()||'';
    if(!vid)return false;
    const t={id:vid,title:'YouTube video',artist:'YouTube Music',album:'YouTube Music',genre:'Music',provider:'ytmusic',source:'YouTube Music',ad_free:false,cache_allowed:false,duration_ms:0,isrc:'',art_url:'https://i.ytimg.com/vi/'+vid+'/hqdefault.jpg',best_quality:'lossy160'};
    try{ const meta=await fetchOEmbed(qRaw); if(meta.title)t.title=meta.title; if(meta.author)t.artist=meta.author; if(meta.thumb)t.art_url=meta.thumb; }catch(e){}
    go('search'); lastSearchProv='ytmusic'; lastSearchQ=qRaw; searchCache=[t]; fillProviderFilter(); renderSearch(); playTrack(t); return true;
  }
  if(host.includes('spotify.com')||host.includes('soundcloud.com')){
    const prov=host.includes('spotify.com')?'spotify':'soundcloud';
    const t={id:qUrl,title:prov==='spotify'?'Spotify track':'SoundCloud track',artist:prov==='spotify'?'Spotify':'SoundCloud',album:'',genre:'',provider:prov,source:prov==='spotify'?'Spotify (official embed)':'SoundCloud (official embed)',ad_free:false,cache_allowed:false,duration_ms:0,isrc:'',art_url:'',best_quality:'lossy160'};
    if(prov==='soundcloud'){ try{ const meta=await fetchOEmbed(qRaw); if(meta.title)t.title=meta.title; if(meta.author)t.artist=meta.author; if(meta.thumb)t.art_url=meta.thumb; if(meta.embed)t._embed=meta.embed; }catch(e){} }
    go('search'); lastSearchProv=prov; lastSearchQ=qRaw; searchCache=[t]; fillProviderFilter(); renderSearch(); playTrack(t); return true;
  }
  return false;
}
async function playTrack(t){ if(!t)return;
  const cur0=queue[index]; const same0=cur0&&cur0.provider===t.provider&&String(cur0.id)===String(t.id);
  if(t.provider==='ytmusic'){ if(same0){ togglePlay(); return; } queue.push(t); index=queue.length-1; renderQueue(); setNowPlaying(t); openEmbed(ytEmbedUrl(t.id),t.title); return; }
  if(t.provider==='spotify'&&/^[A-Za-z0-9]+$/.test(t.id||'')){ if(same0){ togglePlay(); return; } queue.push(t); index=queue.length-1; renderQueue(); setNowPlaying(t); openEmbed('https://open.spotify.com/embed/track/'+encodeURIComponent(t.id)+'?utm_source=generator',t.title); return; }
  if((t.provider==='spotify'||t.provider==='soundcloud')&&/^https?:\/\//.test(t.id||'')){ if(same0){ togglePlay(); return; } queue.push(t); index=queue.length-1; renderQueue(); setNowPlaying(t); openOEmbed(t); return; }
  const cur=queue[index]; if(cur&&cur.provider===t.provider&&String(cur.id)===String(t.id)){ const a=audio(); if(a.paused)togglePlay(); else a.currentTime=0; return; } queue.push(t); index=queue.length-1; renderQueue(); await actuallyPlay(queue[index]); }
function playQueueAt(i){ const t=queue[i]; if(!t)return; index=i; renderQueue();
  if(t.provider==='ytmusic'){ setNowPlaying(t); openEmbed(ytEmbedUrl(t.id),t.title); return; }
  if(t.provider==='spotify'&&/^[A-Za-z0-9]+$/.test(t.id||'')){ setNowPlaying(t); openEmbed('https://open.spotify.com/embed/track/'+encodeURIComponent(t.id)+'?utm_source=generator',t.title); return; }
  if((t.provider==='spotify'||t.provider==='soundcloud')&&/^https?:\/\//.test(t.id||'')){ setNowPlaying(t); openOEmbed(t); return; }
  actuallyPlay(t);
}
function addToQueue(t,playNow=false){ queue.push(t); if(playNow)index=queue.length-1; renderQueue(); }
async function actuallyPlay(t){
  if(!t)return; stopEmbed(); playing=true;$('#playBtn').innerHTML=icon('pause');
  syncPresence(true);
  $('#npTitle').textContent=t.title||'—';$('#npArtist').innerHTML=t.artist?artistLinkHtml(t.artist):''; updateFavButton(); syncDlButton(t);
  const nimg=document.getElementById('npImg'); if(nimg){ const c=coverFor(t); if(c){ nimg.onerror=()=>{nimg.hidden=true;}; nimg.src=c; nimg.hidden=false; } else { nimg.hidden=true; nimg.removeAttribute('src'); } }
  if(!document.getElementById('lyricsPanel')?.hidden)fetchLyrics();
  const body=playBody(t);
  let url='',stream=null;
  // Instant paths: podcast/demo/local URLs are known upfront — play now, record history in the background.
  const fastUrl=t.provider==='podcast'&&/^https?:\/\//.test(t.id||'')?t.id:t.provider==='demo'?'/api/stream/demo/'+t.id:t.provider==='local'?'/api/stream/local?path='+encodeURIComponent(t.id||''):'';
  if(fastUrl){ url=fastUrl; stream={url,quality:t.best_quality||''}; api('/api/play',{method:'POST',headers:H,body}).catch(()=>{}); }
  else{ const r=await api('/api/play',{method:'POST',headers:H,body}); stream=r&&r.stream?r.stream:null; url=stream&&stream.url?stream.url:''; if(!url&&t.provider==='archive')url=await archiveDirectResolve(t.id);
    if(!url&&t.provider==='soundcloud'&&/^\d+$/.test(String(t.id||''))){ openEmbed(scWidgetUrl(t.id),t.title); playing=true;$('#playBtn').innerHTML=icon('pause'); widgetMsg('Playing via the SoundCloud widget (no full stream for this track).'); return; } }
  $('#quality').textContent=url?(stream?.quality||'—'):'—';
  if(!url){ playing=false;$('#playBtn').innerHTML=icon('play'); notify((stream&&stream.error)||'This source cannot stream here. Try Local, Radio, YouTube Music, or Internet Archive.',false); clearPresence(); return; }
  if(url.toLowerCase().includes('.m3u8')){
    // HLS stream (SoundCloud now serves HLS transcodings only): play via hls.js
    // with in-place recovery (network/media errors, expired signed URLs, stalls),
    // or native HLS where available; otherwise fall back to the official widget.
    if(window.Hls&&Hls.isSupported()){ startHls(t,url,0); prefetchNext(); loadForYou('foryou'); return; }
    const a=audio(); a.removeAttribute('crossorigin'); a.removeAttribute('src'); a.load();
    if(a.canPlayType('application/vnd.apple.mpegurl')){
      a.src=url; a.playbackRate=speed; a.play().catch(()=>{}); prefetchNext(); loadForYou('foryou'); return;
    }
    if(t.provider==='soundcloud'&&/^\d+$/.test(String(t.id||''))){ openEmbed(scWidgetUrl(t.id),t.title); playing=true;$('#playBtn').innerHTML=icon('pause'); return; }
    playing=false;$('#playBtn').innerHTML=icon('play'); notify('This stream needs HLS support (try another source).',false); clearPresence(); return;
  }
  // Route through Web Audio only when the browser allows it (same-origin or CORS-friendly);
  // other external streams play directly so they are not silenced by the audio graph.
  const {audio:a,plan}=prepareAudio(url,t);
  a.src=url; a.playbackRate=speed;
  const eqActive=['eqBass','eqMid','eqTreble'].some(id=>Math.abs(parseFloat(document.getElementById(id)?.value)||0)>0);
  if(plan.mode==='direct'&&eqActive)notify('EQ/balance is unavailable for this stream (browser CORS limits); playing direct.',false);
  try{ await a.play(); }catch(e){ playing=false;$('#playBtn').innerHTML=icon('play'); notify('Playback was blocked or the stream failed. Press Play to try again.',false); clearPresence(); }
  prefetchNext(); // resolve the next track in the background while this one plays
  loadForYou('foryou'); // keep the feed fresh as taste evolves
  if(playing)syncPresence(true);
}
function togglePlay(){ if(embedActive){ embedTogglePlay(); return; } const a=audio(); if(!a.getAttribute('src')){ if(queue[index])playQueueAt(index); return; } if(a.paused){ if(actx&&actx.state==='suspended')actx.resume(); a.play();playing=true;$('#playBtn').innerHTML=icon('pause');}else{a.pause();playing=false;$('#playBtn').innerHTML=icon('play');} syncPresence(true); }
let autoplayOn=localStorage.getItem('relax.autoplay')!=='0';
function setAutoplay(on){ autoplayOn=on; localStorage.setItem('relax.autoplay',on?'1':'0'); const b=document.getElementById('autoBtn'); if(b){ b.classList.toggle('on',on); b.setAttribute('aria-pressed',on?'true':'false'); } }
function toggleAutoplay(){ setAutoplay(!autoplayOn); notify(autoplayOn?'Autoplay on — Relax picks what plays next.':'Autoplay off.'); }
function syncMaxQBtn(){ const b=document.getElementById('maxQBtn'); if(b){ b.classList.toggle('on',!!settings.max_quality); b.setAttribute('aria-pressed',settings.max_quality?'true':'false'); } const cb=document.getElementById('s_max_quality'); if(cb)cb.checked=!!settings.max_quality; const eq=document.getElementById('eqMaxQ'); if(eq)eq.checked=!!settings.max_quality; }
async function toggleMaxQuality(){ settings.max_quality=!settings.max_quality; syncMaxQBtn(); await api('/api/settings',{method:'POST',headers:H,body:form({max_quality:settings.max_quality?'true':'false'})}); notify(settings.max_quality?'Max quality on — always the highest available source.':'Max quality off — balanced quality.'); }
const SEED_PLACEHOLDER_ARTIST=/^(unknown|unknown artist|various artists|youtube music|youtube|playlist|live radio|topic|auto generated by youtube)$/i;
const SEED_PLACEHOLDER_GENRE=/^(music|unknown)$/i;
function seedParamsFor(t){
  const b=new URLSearchParams();
  if(t){
    const artist=String(t.artist||'').trim(), genre=String(t.genre||'').trim();
    if(artist&&!SEED_PLACEHOLDER_ARTIST.test(artist))b.set('seed_artist',artist);
    if(genre&&!SEED_PLACEHOLDER_GENRE.test(genre))b.set('seed_genre',genre);
    if(t.title)b.set('seed_title',String(t.title));
  }
  return b;
}
function localSeedScore(t,cur){
  if(!cur)return 0;
  let s=0;
  const curArtist=String(cur.artist||'').trim(), curGenre=String(cur.genre||'').trim();
  const usableArtist=curArtist&&!SEED_PLACEHOLDER_ARTIST.test(curArtist);
  if(usableArtist&&t.artist&&sameArtist(t.artist,curArtist))s+=8;
  if(usableArtist){
    const title=(t.title||'').toLowerCase();
    const seedWords=artistKey(curArtist).split(' ').filter(w=>w.length>=3&&!['the','and','with','feat','official','music','topic','band','channel','records'].includes(w));
    if(seedWords.some(w=>title.split(/[^a-z0-9]+/).includes(w)))s+=3;
  }
  if(curGenre&&!SEED_PLACEHOLDER_GENRE.test(curGenre)&&t.genre&&t.genre.toLowerCase()===curGenre.toLowerCase())s+=2;
  return s;
}
let warmNextTimer=null;
function warmNext(){
  // Warm the seeded candidate pool in the background so the next autoplay pick
  // is instant instead of doing a cold multi-provider search at track end.
  const cur=queue[index]; if(!cur||!autoplayOn)return;
  const key=trackKey(cur); if(window.__warmNextKey===key)return; window.__warmNextKey=key;
  clearTimeout(warmNextTimer);
  warmNextTimer=setTimeout(()=>{
    const b=seedParamsFor(cur); b.set('limit','16');
    api('/api/recommend?'+b.toString()+quizGenresParam(),{signal:signalTimeout(12000)}).catch(()=>{});
  },450);
}
async function upNext(){
  if(!autoplayOn){ stopPlayback(); return; }
  const cur=queue[index];
  const recent=new Set(queue.slice(-10).map(trackKey));
  if(cur)recent.add(trackKey(cur));
  const pickFrom=(list,strict)=>{
    let best=null,bestScore=-Infinity;
    for(const item of (Array.isArray(list)?list:[])){
      const t=item&&item.track?item.track:item;
      if(!t||!t.id)continue;
      const key=trackKey(t);
      const seedScore=cur?localSeedScore(t,cur):0;
      let s=(item&&typeof item.score==='number'?item.score*8:0)+seedScore;
      if(recent.has(key))s-=1000;
      if(strict&&cur&&seedScore<=0)s-=1000;
      if(s>bestScore){bestScore=s;best=t;}
    }
    return bestScore>-500?best:null;
  };
  let pick=null;
  if(cur){
    // One seeded request: server keeps candidates inside the current artist/genre
    // lane, so no random genre jump and no chain of slow fallback searches.
    const b=seedParamsFor(cur); b.set('limit','30');
    try{ const rec=await api('/api/recommend?'+b.toString()+quizGenresParam(),{signal:signalTimeout(9000)}); pick=pickFrom(rec,false); }catch(e){}
    if(!pick&&cur.artist){
      try{ const r=await api('/api/search?q='+encodeURIComponent(cur.artist)+'&limit=24',{signal:signalTimeout(8000)}); pick=pickFrom(r,true); }catch(e){}
    }
    if(!pick){ notify('No more songs from '+(cur.artist||'this artist')+' right now — try another source or search.',false); stopPlayback(); return; }
  } else {
    try{ const rec=await api('/api/recommend?limit=24'+quizGenresParam(),{signal:signalTimeout(12000)}); pick=pickFrom(rec,false); }catch(e){}
    if(!pick){ stopPlayback(); return; }
  }
  queue.push(pick); index=queue.length-1; renderQueue(); playQueueAt(index);
}
function playBody(t){ return form({id:t.id||'',title:t.title||'',artist:t.artist||'',album:t.album||'',genre:t.genre||'',provider:t.provider||'demo',source:t.source||'',ad_free:String(!!t.ad_free),cache_allowed:String(!!t.cache_allowed||t.provider==='demo'||t.provider==='local'||t.provider==='archive'),duration_ms:String(t.duration_ms||0),isrc:t.isrc||'',popularity:String(t.popularity||0)}); }
let prefetchTimer=null;
function prefetchSoon(t){ clearTimeout(prefetchTimer); prefetchTimer=setTimeout(()=>prefetchTrack(t),180); }
function prefetchTrack(t){
  if(!t)return;
  // History-free resolve: warms server caches (signed URLs) without recording a play.
  if(t.provider!=='soundcloud'&&t.provider!=='archive')return;
  const key=t.provider+':'+t.id;
  const seen=window.__prefetchedKeys||(window.__prefetchedKeys=new Set());
  if(seen.has(key))return; seen.add(key); if(seen.size>500)seen.clear();
  api('/api/resolve',{method:'POST',headers:H,body:playBody(t)}).catch(()=>{});
}
function prefetchNext(){
  // Resolve the next Archive/SoundCloud track NOW (server caches the signed URL),
  // so pressing Next / track-end transition is instant instead of a fresh lookup.
  prefetchTrack(queue[index+1]);
}
function next(){ if(!queue.length){ upNext(); return; } if(shuffle){ let ni=index; do{ ni=Math.floor(Math.random()*queue.length); }while(queue.length>1&&ni===index); index=ni; } else if(index<queue.length-1){ index++; } else if(autoplayOn){ upNext(); return; } else index=0; playQueueAt(index); }
function prev(){ if(!queue.length)return; const a=audio(); if(!embedActive&&a.currentTime>3){a.currentTime=0;return;} index=(index-1+queue.length)%queue.length; playQueueAt(index); }
function toggleShuffle(){ shuffle=!shuffle;const b=$('#shuffleBtn');b.classList.toggle('on',shuffle);b.setAttribute('aria-pressed',shuffle?'true':'false'); }
function cycleRepeat(){ repeat=repeat==='off'?'all':repeat==='all'?'one':'off';const b=$('#repeatBtn');b.innerHTML=repeat==='one'?icon('repeat1'):icon('repeat');b.classList.toggle('on',repeat!=='off');b.setAttribute('aria-pressed',repeat!=='off'?'true':'false'); }
function renderQueue(){ const el=document.getElementById('lib-queue'); if(!el)return;
  el.innerHTML=queue.length?`<button class="ghost" onclick="clearQueue()">Clear queue</button>`+queue.map((t,i)=>`<div class="item ${i===index?'current':''}">${artHtml(t)}<div class="meta"><div class="t">${esc(t.title)}</div><div class="a">${esc(t.artist)}</div></div><button class="primary" data-p="${i}">Play</button><button class="ghost" data-r="${i}"><span data-icon="x"></span></button></div>`).join(''):'<p class="muted">Queue empty. Add songs with <span data-icon="plus"></span>.</p>';
  el.querySelectorAll('[data-p]').forEach(b=>b.onclick=()=>playQueueAt(+b.dataset.p));
  el.querySelectorAll('[data-r]').forEach(b=>b.onclick=()=>removeFromQueue(+b.dataset.r)); }
function removeFromQueue(i){ if(i<0||i>=queue.length)return; const wasCurrent=i===index; queue.splice(i,1); if(i<index)index--; if(!queue.length){ index=-1; stopPlayback(); } else if(wasCurrent){ index=Math.min(i,queue.length-1); renderQueue(); playQueueAt(index); return; } else if(index>=queue.length)index=queue.length-1; renderQueue(); }
function clearQueue(){ queue=[];index=-1; stopPlayback(); renderQueue(); updateFavButton(); }

async function rate(kind){ const t=queue[index];if(!t)return; await api('/api/history',{method:'POST',headers:H,body:form({id:t.id||'',title:t.title||'',artist:t.artist||'',genre:t.genre||'',provider:t.provider||'demo',action:kind,cache_allowed:String(!!t.cache_allowed),ad_free:String(!!t.ad_free)})}); if(kind==='skip')next(); loadForYou('foryou'); }

// ---------- downloads ----------
// Honest gating: only sources that permit keeping a copy are downloadable.
// SoundCloud goes through SoundCloud's official creator-enabled download
// endpoint using the user's own SoundCloud sign-in; YouTube Music/Spotify/Radio
// never rip streams and explain why instead of pretending.
function downloadBlockedReason(t){
  if(!t)return 'Play or pick a song first.';
  const p=t.provider||'demo';
  if(p==='ytmusic')return "YouTube Music plays through YouTube's official embedded player, so Relax can't save a copy (no stream ripping).";
  if(p==='spotify')return "Spotify plays only through Spotify's official embedded player in Relax, so there's no stream to download.";
  if(p==='radio')return "Live radio can't be downloaded as a song.";
  if(p==='soundcloud'&&!/^\d+$/.test(String(t.id||'')))return 'For SoundCloud, pick a track from search results (or paste its soundcloud.com link) so Relax has the track id needed for creator-enabled downloads.';
  if(!['demo','local','archive','podcast','soundcloud'].includes(p))return 'This source has no official download in Relax.';
  return '';
}
function downloadTitleFor(t){
  if(!t)return 'Download';
  const p=t.provider||'demo';
  if(p==='soundcloud')return 'Download original (creator-enabled tracks; needs SoundCloud sign-in in Settings → Connections)';
  if(p==='ytmusic'||p==='spotify')return 'Not downloadable — plays through an official embed';
  if(p==='radio')return 'Not downloadable — live radio';
  return 'Download a copy you can keep';
}
let downloading=false;
function syncDlButton(t){
  const btn=document.getElementById('dlBtn'); if(!btn)return;
  if(downloading)return;
  btn.disabled=false; btn.classList.remove('busy'); btn.setAttribute('aria-busy','false');
  btn.title=downloadTitleFor(t||queue[index]);
}
async function downloadTrack(t){
  if(!t){ notify('Play or pick a song first.',false); return; }
  const blocked=downloadBlockedReason(t);
  if(blocked){ notify(blocked,false); return; }
  if(downloading){ notify('A download is already in progress — wait for it to finish.',false); return; }
  downloading=true;
  const cur=queue[index]; const isCur=!!cur&&trackKey(cur)===trackKey(t);
  const btn=document.getElementById('dlBtn');
  const setBusy=(on)=>{ if(!btn||!isCur)return; btn.disabled=on; btn.classList.toggle('busy',on); btn.setAttribute('aria-busy',on?'true':'false'); btn.title=on?'Downloading…':downloadTitleFor(t); };
  setBusy(true);
  const p=t.provider||'demo';
  notify('Downloading '+(t.title||'track')+(p==='soundcloud'?' from SoundCloud…':'…'));
  try{
    const body=form({provider:p,id:t.id||'',title:t.title||'',artist:t.artist||'',album:t.album||'',genre:t.genre||'',cache_allowed:String(!!t.cache_allowed||p==='demo'||p==='local'||p==='archive'||p==='podcast')});
    const r=await api('/api/download',{method:'POST',headers:H,body});
    if(r&&r.ok){
      const a=document.createElement('a');a.href=r.url;a.download=r.name||'';document.body.appendChild(a);a.click();a.remove();
      notify('Saved '+(r.name||'download')+' — find it in Library → Downloads.');
    } else {
      notify((r&&r.error)||'Could not download this track. Downloadable: local files, demo tracks, Internet Archive, podcast episodes, and creator-enabled SoundCloud originals (with SoundCloud sign-in).',false);
    }
  } finally { downloading=false; setBusy(false); }
}
async function downloadCurrent(){ const t=queue[index]; if(!t){ notify('Play or pick a song first.',false); return; } downloadTrack(t); }
async function clearCache(){ await api('/api/cache/clear',{method:'POST'}); }

// ---------- favorites ----------
function trackKey(t){ return (t&&t.provider||'demo')+'\u0000'+(t&&t.id||''); }
async function refreshFavorites(){ const d=await api('/api/favorites'); favoriteKeys=new Set((Array.isArray(d)?d:[]).map(trackKey)); updateFavButton(); }
function updateFavButton(){ const b=$('#favBtn'); if(!b)return; const t=queue[index]; const on=!!t&&favoriteKeys.has(trackKey(t)); b.classList.toggle('on',on); b.title=on?'Remove from favorites':'Favorite'; b.setAttribute('aria-pressed',on?'true':'false'); }
async function toggleFavorite(){ const t=queue[index]; if(!t)return; if(!favoriteKeys.size)await refreshFavorites(); const key=trackKey(t), isFav=favoriteKeys.has(key);
  await api('/api/favorite',{method:'POST',headers:H,body:form({provider:t.provider||'demo',id:t.id||'',title:t.title||'',artist:t.artist||'',genre:t.genre||'',ad_free:String(!!t.ad_free),cache_allowed:String(!!t.cache_allowed||t.provider==='demo'||t.provider==='local'||t.provider==='archive'),action:isFav?'remove':'add'})});
  if(isFav)favoriteKeys.delete(key); else favoriteKeys.add(key); updateFavButton(); notify(isFav?'Removed from favorites.':'Added to favorites.',true); }

// ---------- lyrics (LRCLIB: free, no key) ----------
let lyricsFor='';
function toggleLyrics(){
  const p=document.getElementById('lyricsPanel'); if(!p)return;
  const opening=p.hidden; p.hidden=!opening;
  const b=document.getElementById('lyrBtn'); if(b)b.setAttribute('aria-pressed',opening?'true':'false');
  if(opening)fetchLyrics();
}
async function fetchLyrics(){
  const t=queue[index]; const el=document.getElementById('lyricsText'); if(!el)return;
  if(!t){ el.textContent='Play a song first.'; return; }
  const key=(t.provider||'')+':'+(t.id||'')+':'+(t.title||'');
  if(lyricsFor===key)return;
  lyricsFor=key; lyricsCur={lines:[],playIdx:-1}; lyricsTransCache={}; lyricsTransError='';
  el.textContent='Finding lyrics...';
  try{
    let j=null;
    // Strip video-title baggage ("Artist - Song (Official Video)") so lookups match the song itself.
    let cleanTitle=(t.title||'').trim();
    const art=(t.artist||'').trim();
    if(art&&cleanTitle.toLowerCase().startsWith(art.toLowerCase())){ const rest=cleanTitle.slice(art.length).replace(/^\s*[-:]\s*/,''); if(rest)cleanTitle=rest; }
    for(let i=0;i<4;i++){ const n=cleanTitle.replace(/\s*\([^)]*\)\s*$/,'').replace(/\s*\[[^\]]*\]\s*$/,'').replace(/\s*-\s*(official|lyrics?|audio|video|hd|4k|remaster|visualizer|karaoke|cover|lyric video|official music video).*$/i,'').trim(); if(n===cleanTitle)break; cleanTitle=n; }
    if(!cleanTitle)cleanTitle=t.title||'';
    const titleFold=lyricsFold(cleanTitle);
    const r=await fetch('https://lrclib.net/api/get?track_name='+encodeURIComponent(cleanTitle)+'&artist_name='+encodeURIComponent(t.artist||''));
    if(r.ok)j=await r.json();
    if(!j||(!j.plainLyrics&&!j.syncedLyrics)){
      const searches=[cleanTitle+' '+(t.artist||''),cleanTitle];
      if(art)searches.push(art+' '+cleanTitle,art+' - '+cleanTitle);
      for(const qq of searches){
        try{ const r2=await fetch('https://lrclib.net/api/search?q='+encodeURIComponent(qq)); if(!r2.ok)continue; const arr=await r2.json(); const list=Array.isArray(arr)?arr:[]; j=list.find(x=>(x.plainLyrics||x.syncedLyrics)&&lyricsFold(x.trackName||'').includes(titleFold.slice(0,18)))||list.find(x=>x.plainLyrics||x.syncedLyrics)||null; if(j)break; }catch(e){}
      }
    }
    if(lyricsFor!==key)return;
    if(j&&(j.plainLyrics||j.syncedLyrics)){
      lyricsCur=parseLyrics(j);
      if(lyricsLang!=='orig'&&lyricsMode!=='orig')await ensureTranslation();
      if(lyricsFor!==key)return;
      renderLyrics();
    }else{
      lyricsCur={lines:[],playIdx:-1};
      renderLyrics();
    }
  }catch(e){ if(lyricsFor===key)el.textContent='Lyrics unavailable right now (connection).'; }
}
let lyricsCur={lines:[],playIdx:-1};
let lyricsLang=(()=>{ try{ return localStorage.getItem('relax.lyricsLang')||'orig'; }catch(e){ return 'orig'; } })();
let lyricsMode=(()=>{ try{ const m=localStorage.getItem('relax.lyricsMode')||'trans'; return ['orig','trans','both'].includes(m)?m:'trans'; }catch(e){ return 'trans'; } })();
let lyricsTransCache={};
let lyricsTransError='';
function parseLyrics(j){
  const lines=[];
  const synced=String(j.syncedLyrics||'');
  if(synced){
    for(const raw of synced.split('\n')){
      const m=raw.match(/\[(\d+):(\d+(?:\.\d+)?)\](.*)/); if(!m)continue;
      const tline=+m[1]*60+parseFloat(m[2]); const rest=m[3];
      let words=null, text=rest;
      if(rest.includes('<')){
        words=[]; const wre=/<(\d+):(\d+(?:\.\d+)?)>([^<]*?)(?=<\d+:[\d.]+>|$)/g; let wm,plain='';
        while((wm=wre.exec(rest))!==null){ words.push({t:+wm[1]*60+parseFloat(wm[2]),text:wm[3]}); plain+=wm[3]; }
        if(words.length)text=plain; else words=null;
      }
      lines.push({t:tline,text:text.trim(),words});
    }
  }
  if(lines.length)return {lines,playIdx:-1};
  return {lines:String(j.plainLyrics||'').split('\n').map(x=>({t:-1,text:x})).filter(x=>x.text.trim()!==''),playIdx:-1};
}
function lyricsFold(s){ return String(s||'').toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g,'').replace(/[\u2018\u2019\u00b4`']/g,'').replace(/\s+/g,' ').trim(); }
async function translateText(text,langPair){
  const q=String(text||'').trim(); if(!q)return '';
  const r=await fetch('https://api.mymemory.translated.net/get?q='+encodeURIComponent(q)+'&langpair='+encodeURIComponent(langPair));
  if(!r.ok)throw new Error('translation HTTP '+r.status);
  const j=await r.json();
  const status=+(j.responseStatus||200); if(status>=400)throw new Error(j.responseDetails||j.responseData?.responseDetails||('translation status '+status));
  const tr=j.responseData&&j.responseData.translatedText?String(j.responseData.translatedText):'';
  if(!tr)throw new Error('empty translation');
  const bad=tr.toUpperCase(); if(bad.includes('INVALID SOURCE LANGUAGE')||bad.includes('INVALID TARGET LANGUAGE')||bad.includes('QUOTAFINISHED')||bad.includes('PLEASE SELECT TWO DISTINCT LANGUAGES')||bad.includes('UNABLE TO AUTODETECT')||bad.includes('QUERY EMPTY')||bad.includes('NO QUERY'))throw new Error(tr);
  try{ const ta=document.createElement('textarea'); ta.innerHTML=tr; return ta.value; }catch(e){ return tr; }
}
async function translateGroup(originalLines,langPair){
  if(!originalLines.length)return [];
  const original=originalLines.join('\n');
  try{
    const tr=await translateText(original,langPair);
    const translated=String(tr).replace(/\r/g,'').split('\n');
    if(translated.length===originalLines.length)return translated;
  }catch(e){ /* fall through to per-line recovery */ }
  // Some translation services add/remove newlines or reject a chunk; recover
  // line-by-line so karaoke translations stay aligned with the correct sung line.
  const out=[]; let failed=false;
  for(const line of originalLines){
    try{ out.push(await translateText(line,langPair)); }
    catch(e){ failed=true; out.push(line); }
  }
  if(failed)lyricsTransError='Some lines could not be translated; originals are shown. Press Retry.';
  return out;
}
async function ensureTranslation(){
  if(lyricsLang==='orig'||lyricsMode==='orig'||lyricsTransCache[lyricsLang]||!lyricsCur.lines.length)return;
  lyricsTransError='';
  const targetLang=lyricsLang;
  const songKey=lyricsFor;
  const langPair=targetLang==='en' ? 'autodetect|en' : 'en|'+targetLang;
  const sourceLines=lyricsCur.lines.map(l=>String(l.text||'').trim());
  const output=new Array(sourceLines.length).fill('');
  let i=0;
  try{
    while(i<sourceLines.length){
      if(!sourceLines[i]){ output[i]=''; i++; continue; }
      let j=i,size=0; const chunk=[];
      while(j<sourceLines.length&&sourceLines[j]){
        if(chunk.length&&(size+sourceLines[j].length+1)>320)break;
        chunk.push(sourceLines[j]); size+=sourceLines[j].length+1; j++;
      }
      const translated=await translateGroup(chunk,langPair);
      for(let k=0;k<chunk.length;k++)output[i+k]=translated[k]||chunk[k];
      i=j;
    }
    if(lyricsFor!==songKey||lyricsLang!==targetLang)return;
    // Failed lines remain original so karaoke stays aligned; Retry clears cache.
    lyricsTransCache[targetLang]=output;
  }catch(e){
    lyricsTransError='Translation failed; original lyrics are shown. Press Retry.';
    lyricsTransCache[targetLang]=sourceLines.slice(); // render originals without breaking karaoke
  }
}
function renderLyrics(){
  const el=document.getElementById('lyricsText'); if(!el)return;
  const showTranslation=lyricsLang!=='orig'&&lyricsMode!=='orig';
  const trans=showTranslation?lyricsTransCache[lyricsLang]:null;
  if(!lyricsCur.lines.length){ el.innerHTML='<span class="muted">No lyrics found for this track.</span>'; return; }
  el.innerHTML=lyricsCur.lines.map((ln,i)=>{
    const tr=trans&&trans[i]?trans[i]:null;
    let main;
    if(showTranslation&&lyricsMode==='trans'&&tr)main=esc(tr);
    else if(ln.words)main=ln.words.map(w=>`<span class="lyr-w" data-t="${w.t}">${esc(w.text)}</span>`).join('');
    else main=esc(ln.text);
    const both=(showTranslation&&lyricsMode==='both'&&tr)?`<div class="lyr-trans">${esc(tr)}</div>`:'';
    return `<div class="lyr-line" data-t="${ln.t}" data-i="${i}">${main}${both}</div>`;
  }).join('');
  const status=document.getElementById('lyricsStatus'); if(status)status.textContent=lyricsTransError||(showTranslation&&trans?(lyricsLang==='en'?'English translation — original-language source detected automatically':'Translated'):'');
  lyricsCur.playIdx=-1;
  updateLyricsHighlight(audio().currentTime||0,true);
}
async function setLyricsLang(lang){
  lyricsLang=lang; try{localStorage.setItem('relax.lyricsLang',lang);}catch(e){}
  const modeEl=document.getElementById('lyrMode'); if(modeEl)modeEl.style.display=lang==='orig'?'none':'';
  const el=document.getElementById('lyricsText');
  if(lyricsCur.lines.length&&lang!=='orig'&&lyricsMode!=='orig'){ if(el)el.textContent='Translating...'; await ensureTranslation(); }
  renderLyrics();
}
function setLyricsMode(m){ lyricsMode=['orig','trans','both'].includes(m)?m:'trans'; try{localStorage.setItem('relax.lyricsMode',lyricsMode);}catch(e){} if(lyricsMode!=='orig')ensureTranslation().then(renderLyrics); else renderLyrics(); }
async function retryTranslation(){ if(lyricsLang==='orig'||lyricsMode==='orig')return; delete lyricsTransCache[lyricsLang]; lyricsTransError=''; const el=document.getElementById('lyricsText'); if(el)el.textContent='Translating...'; await ensureTranslation(); renderLyrics(); }
async function copyLyrics(which){
  if(!lyricsCur.lines.length){ notify('No lyrics to copy.',false); return; }
  let text='';
  if(which==='translation'){
    const trans=lyricsTransCache[lyricsLang]||[];
    text=lyricsCur.lines.map((l,i)=>trans[i]||l.text||'').join('\n');
  } else if(which==='both'){
    const trans=lyricsTransCache[lyricsLang]||[];
    text=lyricsCur.lines.map((l,i)=>((l.text||'')+(trans[i]?'\n'+trans[i]:''))).join('\n\n');
  } else text=lyricsCur.lines.map(l=>l.text||'').join('\n');
  try{ await navigator.clipboard.writeText(text); notify(which==='translation'?'Translated lyrics copied.':'Lyrics copied.'); }
  catch(e){ notify('Could not copy lyrics.',false); }
}
function updateLyricsHighlight(ct,force){
  const el=document.getElementById('lyricsText'); if(!el||!lyricsCur.lines.length)return;
  const lines=lyricsCur.lines;
  let idx=-1,lo=0,hi=lines.length-1;
  while(lo<=hi){ const mid=(lo+hi)>>1; if(lines[mid].t>=0&&lines[mid].t<=ct){ idx=mid; lo=mid+1; } else hi=mid-1; }
  if(idx!==lyricsCur.playIdx||force){
    lyricsCur.playIdx=idx;
    el.querySelectorAll('.lyr-line').forEach((n,i)=>n.classList.toggle('active',i===idx));
    const act=el.children[idx];
    if(act)el.scrollTop=Math.max(0,act.offsetTop-el.clientHeight/2+act.clientHeight/2);
  }
  const act=el.children[idx];
  if(act)act.querySelectorAll('.lyr-w').forEach(w=>w.classList.toggle('active',parseFloat(w.dataset.t)<=ct));
}
// ---------- self-update check (GitHub Releases; server-backed, startup + every 6h) ----------
const APP_VERSION='0.1.4';
function cmpVer(a,b){ const pa=String(a).split('.').map(x=>parseInt(x)||0),pb=String(b).split('.').map(x=>parseInt(x)||0); for(let i=0;i<Math.max(pa.length,pb.length);i++){ const d=(pa[i]||0)-(pb[i]||0); if(d)return d; } return 0; }
function pickUpdateAsset(assets,preferApk){
  const list=Array.isArray(assets)?assets:[];
  const usable=list.filter(a=>a&&a.browser_download_url&&!/downloader/i.test(a.name||''));
  if(preferApk) return usable.find(a=>/\.apk$/i.test(a.name||''))||usable.find(a=>/setup/i.test(a.name||'')&&/\.exe$/i.test(a.name||''))||usable.find(a=>/\.zip$/i.test(a.name||''))||null;
  return usable.find(a=>/setup/i.test(a.name||'')&&/\.exe$/i.test(a.name||''))
    ||usable.find(a=>/install/i.test(a.name||'')&&/\.exe$/i.test(a.name||''))
    ||usable.find(a=>/\.msi$/i.test(a.name||''))
    ||usable.find(a=>/\.exe$/i.test(a.name||''))
    ||usable.find(a=>/\.apk$/i.test(a.name||''))
    ||usable.find(a=>/\.zip$/i.test(a.name||''))
    ||null;
}
function installAndroidUpdate(j,st,silent){
  const link=j.asset_url||j.release_url||'';
  if(!link){ if(st)st.textContent='Release has no Android APK yet; open the release page.'; return; }
  if(st)st.textContent='Update available: v'+(j.latest_version||'')+' — downloading Android APK…';
  const bridge=window.RelaxAndroid||null;
  try{
    if(bridge&&bridge.canInstall&&!bridge.canInstall()){ bridge.openInstallPermission&&bridge.openInstallPermission(); notify('Allow Relax to install apps, then check for updates again.',false); return; }
    if(bridge&&bridge.update){ const started=bridge.update(j.asset_url||link); if(started===false){ window.open(link,'_blank','noopener'); } return; }
  }catch(e){}
  try{ window.open(j.asset_url||link,'_blank','noopener'); }catch(e){ if(st)st.textContent='Tap “Download update” for the Android APK.'; }
}
async function installUpdateNow(latest,st){
  try{
    if(st)st.textContent='Downloading v'+latest+' installer…';
    const r=await api('/api/update/install',{method:'POST',headers:H,signal:signalTimeout(180000)});
    const already=r&&!r.ok&&String(r.error||'').includes('already in progress');
    if((r&&r.ok)||already){
      if(st)st.textContent='Installer opened for v'+latest+' — confirm it to finish. Relax will close now.';
      notify('Installer opened — confirm it to finish updating Relax.');
      setTimeout(()=>{ try{window.close();}catch(e){} },1600);
    } else {
      const msg=(r&&r.error)||'Could not start the installer.';
      if(st)st.textContent=msg;
      notify(msg,false);
    }
  }catch(e){ if(st)st.textContent='Update download failed: '+e.message; notify('Update download failed.',false); }
}
function installUpdateFromUI(){
  const latest=(localStorage.getItem('relax.latestVersion')||'').trim();
  installUpdateNow(latest||'latest',document.getElementById('updStatus'));
}
async function checkForUpdates(silent){
  const st=document.getElementById('updStatus'); const link=document.getElementById('updLink');
  let repo=(localStorage.getItem('relax.ghRepo')||'').trim();
  try{
    const status=await api('/api/update/status');
    if(status&&status.repo){
      if(!repo){ repo=status.repo; localStorage.setItem('relax.ghRepo',repo); }
      else if(status.repo!==repo){ repo=status.repo; localStorage.setItem('relax.ghRepo',repo); const gh=document.getElementById('ghRepo'); if(gh)gh.value=repo; }
    }
    if(!repo){ if(st)st.textContent='Add your GitHub repo (owner/repo), publish a Release with Relax-Setup.exe attached, then press Save & check.'; return null; }
    if(st)st.textContent='Checking GitHub…';
    let j=await api('/api/update/check?repo='+encodeURIComponent(repo));
    if(j&&j.ok)j._fromServer=true;
    if(!j||!j.ok){
      // Fallback: direct GitHub API (older server builds / static hosting).
      const r=await fetch('https://api.github.com/repos/'+repo+'/releases/latest',{headers:{Accept:'application/vnd.github+json'}});
      if(!r.ok)throw new Error('GitHub HTTP '+r.status+' — check the repo is public and has a published Release');
      const raw=await r.json();
      const asset=pickUpdateAsset(raw.assets,isAndroidApp());
      const latest=String(raw.tag_name||'').replace(/^v/i,'');
      j={ok:true,repo,current_version:APP_VERSION,latest_version:latest,update_available:!!latest&&cmpVer(latest,APP_VERSION)>0,asset_name:asset?(asset.name||''):'' ,asset_url:asset?asset.browser_download_url:'',release_url:raw.html_url||''};
    }
    const current=j.current_version||APP_VERSION;
    const latest=j.latest_version||'';
    const avail=!!j.update_available;
    if(latest)localStorage.setItem('relax.latestVersion',latest);
    if(st)st.textContent=j.error?('Update check failed: '+j.error):(avail?('Update available: v'+current+' → v'+latest):('You are up to date (v'+current+(latest?', latest: v'+latest:'')+').'));
    if(link){
      const href=j.asset_url||j.release_url||'';
      if(avail&&href){ link.href=href; link.textContent='Download update ('+(j.asset_name||'installer')+')'; link.hidden=false; }
      else link.hidden=true;
    }
    const ib=document.getElementById('updInstallBtn');
    if(ib){
      const winExe=/\.exe$/i.test(String(j.asset_name||''))&&/setup|install/i.test(String(j.asset_name||''));
      ib.hidden=!(avail&&j._fromServer&&!isAndroidApp()&&winExe);
    }
    if(avail){
      if(isAndroidApp()){
        if(silent)notify('Update available: v'+latest+' — downloading Android update.');
        installAndroidUpdate(j,st,silent);
      } else if(silent){
        // Never install silently. Only tell the user; installation is a manual button press.
        notify('Update available: v'+latest+' — open Settings → Updates to install it.');
      }
    }
    return j;
  }catch(e){
    if(st)st.textContent='Update check failed: '+e.message;
    if(!silent)notify('Update check failed (check the repo name / connection).',false);
    return null;
  }
}
function saveGhRepo(){
  const el=document.getElementById('ghRepo');
  const v=(el?.value||'').trim().replace(/^https?:\/\/(www\.)?github\.com\//,'').replace(/\.git$/,'').replace(/\/$/,'').split('/').filter(Boolean).slice(0,2).join('/');
  localStorage.setItem('relax.ghRepo',v); if(el)el.value=v;
  api('/api/update/config',{method:'POST',headers:H,body:form({repo:v})}).then(()=>checkForUpdates(false));
}

// ---------- library ----------
function libTab(which,btn){ document.querySelectorAll('#view-library .tab').forEach(t=>t.classList.remove('active'));if(btn)btn.classList.add('active');
  ['fav','playlists','downloads','recents','queue','stats'].forEach(k=>{const el=document.getElementById('lib-'+k);if(el)el.hidden=(k!==which);});
  if(which==='fav')loadFavs(); if(which==='playlists')loadPlaylists(); if(which==='downloads')loadDownloads(); if(which==='recents')loadRecents(); if(which==='queue')renderQueue(); if(which==='stats')loadStats(); }
async function loadFavs(){ const d=await api('/api/favorites');const list=Array.isArray(d)?d:[];const el=$('#lib-fav');el.innerHTML=list.length?list.map(t=>`<div class="item">${artHtml(t)}<div class="meta"><div class="t">${esc(t.title)}</div><div class="a">${esc(t.artist)}</div></div><button class="primary" data-p>Play</button><button class="ghost" data-r>Remove</button></div>`).join(''):'<p class="muted">No favorites yet.</p>';el.querySelectorAll('[data-p]').forEach((b,i)=>b.onclick=()=>playTrack(norm(list[i])));el.querySelectorAll('[data-r]').forEach((b,i)=>b.onclick=async()=>{await api('/api/favorite',{method:'POST',headers:H,body:form({provider:list[i].provider,id:list[i].id,action:'remove'})});favoriteKeys.delete(trackKey(list[i]));updateFavButton();loadFavs();}); }
async function loadPlaylists(){ const names=await api('/api/playlists');const el=$('#lib-playlists');const list=Array.isArray(names)?names:[];
  el.innerHTML=`<div class="row"><input type="text" id="plName" placeholder="New playlist name" style="max-width:240px"><button class="primary" onclick="createPlaylist()">Create</button></div>`+(list.length?list.map(n=>`<div class="item"><div class="meta"><div class="t">${esc(n)}</div></div><button class="primary" data-open="${esc(n)}">Open</button><button class="ghost" data-del="${esc(n)}">Delete</button></div>`).join(''):'<p class="muted">No playlists. Create one above.</p>');
  el.querySelectorAll('[data-open]').forEach(b=>b.onclick=()=>openPlaylist(b.dataset.open));el.querySelectorAll('[data-del]').forEach(b=>b.onclick=async()=>{await api('/api/playlist/delete',{method:'POST',headers:H,body:'name='+encodeURIComponent(b.dataset.del)});loadPlaylists();}); }
async function createPlaylist(){ const n=$('#plName').value.trim();if(!n)return;await api('/api/playlist/create',{method:'POST',headers:H,body:'name='+encodeURIComponent(n)});loadPlaylists(); }
async function openPlaylist(name){ const d=await api('/api/playlist?name='+encodeURIComponent(name));const list=Array.isArray(d)?d:[];const el=$('#lib-playlists');
  el.innerHTML=`<button class="ghost" onclick="loadPlaylists()">← back</button><h3>${esc(name)}</h3>`+(list.length?list.map(t=>`<div class="item">${artHtml(t)}<div class="meta"><div class="t">${esc(t.title)}</div><div class="a">${esc(t.artist)}</div></div><button class="primary" data-p>Play</button></div>`).join(''):'<p class="muted">Empty.</p>');
  el.querySelectorAll('[data-p]').forEach((b,i)=>b.onclick=()=>playTrack(norm(list[i]))); }
async function loadDownloads(){ const d=await api('/api/downloads');const list=Array.isArray(d)?d:[];const el=$('#lib-downloads');
  el.innerHTML=(list.length?list.map(x=>`<div class="item"><div class="meta"><div class="t">${esc(x.name)}</div><div class="a">${x.bytes} bytes</div></div><a class="primary" style="padding:9px 14px;border-radius:12px" href="${x.url}" download>Download</a></div>`).join(''):'<p class="muted">No downloads yet. Press Download on a song.</p>')
    +(list.length?'<div class="row"><button class="primary" onclick="downloadAllZip()"><span data-icon="download"></span> Download all (ZIP)</button><button class="ghost" onclick="clearDownloads()">Clear</button></div>':'')
    +'<p class="muted small">Only sources you\'re licensed to keep: local files, demo tracks, Internet Archive (public domain / Creative Commons), podcast episodes, and SoundCloud tracks whose creator enabled downloads (sign in with SoundCloud in Settings → Connections). YouTube Music, Spotify and live radio play through their official players and can\'t be saved. MP3 conversion of legal files isn\'t bundled; convert a saved WAV yourself.</p>'; }
async function clearDownloads(){ await api('/api/downloads/clear',{method:'POST'});loadDownloads(); }
async function downloadAllZip(){ window.location.href='/api/downloads/zip'; }
async function downloadAllFavorites(){
  // batch-download only LEGAL favorites (ad-free/owned/cacheable). Honest; no ripping.
  const favs=await api('/api/favorites'); const list=(Array.isArray(favs)?favs:[]).filter(t=>t.cache_allowed||t.ad_free||t.provider==='demo'||t.provider==='local');
  if(!list.length){notify('No legal favorites to download.',false);return;}
  const b=new URLSearchParams(); b.set('count',String(list.length));
  list.forEach((t,i)=>{ b.set('t'+i+'_provider',t.provider||'demo'); b.set('t'+i+'_id',t.id||''); b.set('t'+i+'_title',t.title||''); b.set('t'+i+'_cache_allowed',String(!!t.cache_allowed||t.provider==='demo'||t.provider==='local')); });
  const r=await api('/api/download/batch',{method:'POST',headers:H,body:b.toString()}); notify('Downloaded '+((r&&r.saved)||0)+' legal tracks. Get ZIP from Downloads.'); }
async function loadRecents(){ const d=await api('/api/recents');const list=Array.isArray(d)?d:[];const el=$('#lib-recents');el.innerHTML=list.length?list.map(t=>`<div class="item">${artHtml(t)}<div class="meta"><div class="t">${esc(t.title)}</div><div class="a">${esc(t.artist)}</div></div><button class="primary" data-p>Play</button></div>`).join(''):'<p class="muted">Nothing played yet.</p>';el.querySelectorAll('[data-p]').forEach((b,i)=>b.onclick=()=>playTrack(norm(list[i]))); }
async function loadStats(){ const s=await api('/api/stats');const el=$('#lib-stats');const top=a=>(a||[]).map(x=>`<li>${esc(x.name)} (${x.count})</li>`).join('')||'<li class="muted">—</li>';
  el.innerHTML=`<div class="card"><h3>Your listening (local, honest)</h3><p>Plays: <b>${s.plays||0}</b> · Completes: <b>${s.completes||0}</b> · Likes: <b>${s.likes||0}</b> · Skips: <b>${s.skips||0}</b> · Unique: <b>${s.unique_tracks||0}</b></p><h4>Top artists</h4><ul>${top(s.top_artists)}</ul><h4>Top genres</h4><ul>${top(s.top_genres)}</ul></div>`; }
function norm(t){ return {id:t.id,title:t.title,artist:t.artist,album:t.album||'',genre:t.genre||'',provider:t.provider||'demo',source:t.source||t.provider||'',ad_free:!!t.ad_free,cache_allowed:!!t.cache_allowed,duration_ms:t.duration_ms||0,isrc:t.isrc||'',art_url:t.art_url||'',best_quality:t.best_quality||'lossy320',popularity:t.popularity||0,source_url:t.source_url||''}; }

// ---------- sleep timer ----------
function setSleep(min){ if(sleepTimer)clearTimeout(sleepTimer);const m=parseInt(min)||0;if(m>0){sleepTimer=setTimeout(()=>{audio().pause();playing=false;$('#playBtn').innerHTML=icon('play');},m*60000);} }

// ---------- settings ----------
let activeSettingsTab='appearance';
function settingsTab(name,opts={}){
  const valid=['appearance','playback','sources','smartrank','cloud','about'];
  if(!valid.includes(name))name='appearance';
  activeSettingsTab=name;
  document.querySelectorAll('.settings-tab').forEach(b=>{const on=b.dataset.stab===name;b.classList.toggle('active',on);b.setAttribute('aria-selected',on?'true':'false');});
  const filter=document.getElementById('settingsFilter');
  if(filter&&!opts.keepFilter&&filter.value.trim())filter.value='';
  applySettingsFilter(filter?filter.value:'');
  if(opts.scrollTo){ const el=document.getElementById(opts.scrollTo); if(el)setTimeout(()=>el.scrollIntoView({behavior:'smooth',block:'start'}),30); }
}
function applySettingsFilter(qRaw){
  const q=String(qRaw||'').trim().toLowerCase();
  const panes=document.querySelectorAll('#view-settings .settings-pane');
  const none=document.getElementById('settingsNoMatch');
  let matches=0;
  panes.forEach(p=>{
    p.querySelectorAll('.card').forEach(c=>{
      let hit=true;
      if(q){ hit=(c.textContent||'').toLowerCase().includes(q)||String(c.dataset.keywords||'').toLowerCase().includes(q); if(hit)matches++; }
      c.hidden=!hit;
    });
    p.hidden=q?!(p.querySelector('.card:not([hidden])')):(p.dataset.pane!==activeSettingsTab);
  });
  if(none)none.hidden=!(q&&matches===0);
}
function filterSettings(v){ applySettingsFilter(v); }
const WEIGHTS=[['recency','w_recency'],['frequency','w_frequency'],['like','w_like'],['skip','w_skip'],['artist_affinity','w_artist_affinity'],['genre_affinity','w_genre_affinity'],['time_of_day','w_time_of_day'],['session_momentum','w_session_momentum'],['no_ad_bonus','w_no_ad_bonus'],['quality_bonus','w_quality_bonus'],['diversity_penalty','w_diversity_penalty'],['max_per_artist_window','w_max_per_artist_window'],['half_life_secs','w_half_life_secs']];
async function loadSettingsUI(){ settings=await api('/api/settings'); syncMaxQBtn();
  $('#s_theme').value=localStorage.getItem('relax.theme')||(settings.theme==='light'?'light':'dark');$('#s_max_quality').checked=!!settings.max_quality;$('#s_preferred_quality').value=settings.preferred_quality||'lossy320';
  $('#s_no_ad_mode').checked=!!settings.no_ad_mode;$('#s_auto_routing').checked=!!settings.auto_routing;$('#s_cache_enabled').checked=!!settings.cache_enabled;$('#s_reduced_data').checked=!!settings.reduced_data;$('#s_network_mode').value=settings.network_mode||'auto';$('#s_local_music_dir').value=settings.local_music_dir||'music';
  const sbId=document.getElementById('sb_id'); if(sbId){ let v=settings.supabase_id||''; if(!v&&settings.supabase_url)v=settings.supabase_url.replace('https://','').replace('.supabase.co','').split('/')[0]; sbId.value=v; }
  const gh=document.getElementById('ghRepo'); if(gh){ gh.value=localStorage.getItem('relax.ghRepo')||''; api('/api/update/status').then(s=>{ if(s&&s.repo)gh.value=s.repo; if(s&&s.current_version){ const av=document.getElementById('appVersion'); if(av)av.textContent=s.current_version; } }); }
  const w=settings.weights||{};$('#weights').innerHTML=WEIGHTS.map(([l,k])=>`<div class="wrow"><label>${esc(l)}</label><input type="number" step="0.1" data-w="${k}" value="${w[k.replace('w_','')]??''}"></div>`).join('');
  // theme + customization
  const acc=localStorage.getItem('relax.accent');if(acc)$('#s_accent').value=acc;
  const bg=localStorage.getItem('relax.bg');if(bg)$('#s_bg').value=bg;
  const card=localStorage.getItem('relax.card');if(card)$('#s_card').value=card;
  const txt=localStorage.getItem('relax.text');if(txt)$('#s_text').value=txt;
  $('#s_glass').checked=localStorage.getItem('relax.glass')==='1';
  $('#s_glass_blur').value=localStorage.getItem('relax.glass_blur')||'18';
  $('#s_glass_alpha').value=localStorage.getItem('relax.glass_alpha')||'0.55';
  $('#s_radius').value=localStorage.getItem('relax.radius')||'14';
  $('#s_density').value=localStorage.getItem('relax.density')||'1';
  $('#s_font_scale').value=localStorage.getItem('relax.font')||'1';
  $('#s_sidebar_w').value=localStorage.getItem('relax.sidebar')||'248';
  $('#s_spacing').value=localStorage.getItem('relax.spacing')||'1';
  const m=document.getElementById('s_muted');if(m)m.value=localStorage.getItem('relax.muted')||'#9aa3b2';
  const a2=document.getElementById('s_accent2');if(a2)a2.value=localStorage.getItem('relax.accent2')||'#7c5cff';
  const ln=document.getElementById('s_line');if(ln)ln.value=localStorage.getItem('relax.line')||'#262a33';
  const g3=document.getElementById('s_3d');if(g3)g3.checked=localStorage.getItem('relax.3d')==='1';
  const gs=document.getElementById('s_glass_sat');if(gs)gs.value=localStorage.getItem('relax.glass_sat')||'1.5';
  const tt=document.getElementById('s_tilt');if(tt)tt.value=localStorage.getItem('relax.tilt')||'6';
  const pp=document.getElementById('s_perspective');if(pp)pp.value=localStorage.getItem('relax.perspective')||'900';
  const sh=document.getElementById('s_shadow');if(sh)sh.value=localStorage.getItem('relax.shadow')||'1';
  const mo=document.getElementById('s_motion');if(mo)mo.value=localStorage.getItem('relax.motion')||'0.16';
  const ff=document.getElementById('s_font_family');if(ff)ff.value=localStorage.getItem('relax.font_family')||'system';
  const cp=document.getElementById('s_compact_player');if(cp)cp.checked=localStorage.getItem('relax.compact_player')==='1';
  const hc=document.getElementById('s_hide_covers');if(hc)hc.checked=localStorage.getItem('relax.hide_covers')==='1';
  const rm=document.getElementById('s_reduce_motion');if(rm)rm.checked=localStorage.getItem('relax.reduce_motion')==='1';
  const dr=document.getElementById('s_discord_rpc'); if(dr)dr.checked=!!settings.discord_rpc;
  const dcid=document.getElementById('s_discord_client_id'); if(dcid)dcid.value=settings.discord_client_id||'';
  const drEl=document.getElementById('s_discord_rpc'); if(drEl)drEl.onchange=()=>saveDiscordSettings();
  const dcidEl=document.getElementById('s_discord_client_id'); if(dcidEl)dcidEl.onchange=()=>saveDiscordSettings();
  refreshDiscordStatus();
  loadSoundPrefs();
}
async function saveSettings(opts={}){ const b=new URLSearchParams(); const storeColors=opts.storeColors!==false;
 try{
  const theme=$('#s_theme').value; b.set('theme',theme);localStorage.setItem('relax.theme',theme);
  // customization (local). glass/3D always saved; color overrides only when storeColors.
  localStorage.setItem('relax.radius',$('#s_radius').value);localStorage.setItem('relax.density',$('#s_density').value);localStorage.setItem('relax.font',$('#s_font_scale').value);localStorage.setItem('relax.sidebar',$('#s_sidebar_w').value);
  localStorage.setItem('relax.glass_blur',$('#s_glass_blur').value);localStorage.setItem('relax.glass_alpha',$('#s_glass_alpha').value);localStorage.setItem('relax.glass',$('#s_glass').checked?'1':'0');
  localStorage.setItem('relax.3d',document.getElementById('s_3d').checked?'1':'0');localStorage.setItem('relax.glass_sat',document.getElementById('s_glass_sat').value);
  localStorage.setItem('relax.tilt',document.getElementById('s_tilt').value);localStorage.setItem('relax.perspective',document.getElementById('s_perspective').value);localStorage.setItem('relax.shadow',document.getElementById('s_shadow').value);localStorage.setItem('relax.motion',document.getElementById('s_motion').value);
  localStorage.setItem('relax.spacing',document.getElementById('s_spacing').value);
  localStorage.setItem('relax.font_family',document.getElementById('s_font_family')?.value||'system');
  localStorage.setItem('relax.compact_player',document.getElementById('s_compact_player')?.checked?'1':'0');
  localStorage.setItem('relax.hide_covers',document.getElementById('s_hide_covers')?.checked?'1':'0');
  localStorage.setItem('relax.reduce_motion',document.getElementById('s_reduce_motion')?.checked?'1':'0');
  if(storeColors){
    localStorage.setItem('relax.accent',$('#s_accent').value);localStorage.setItem('relax.bg',$('#s_bg').value);localStorage.setItem('relax.card',$('#s_card').value);localStorage.setItem('relax.text',$('#s_text').value);
    localStorage.setItem('relax.muted',document.getElementById('s_muted').value);localStorage.setItem('relax.accent2',document.getElementById('s_accent2').value);localStorage.setItem('relax.line',document.getElementById('s_line').value);
    localStorage.setItem('relax.customColors','1');
  }
  // server-synced functional settings
  b.set('max_quality',$('#s_max_quality').checked);b.set('preferred_quality',$('#s_preferred_quality').value);b.set('no_ad_mode',$('#s_no_ad_mode').checked);b.set('auto_routing',$('#s_auto_routing').checked);b.set('cache_enabled',$('#s_cache_enabled').checked);b.set('reduced_data',$('#s_reduced_data').checked);b.set('network_mode',$('#s_network_mode').value);b.set('local_music_dir',$('#s_local_music_dir').value);
  b.set('discord_rpc',$('#s_discord_rpc')?.checked?'true':'false'); b.set('discord_client_id',($('#s_discord_client_id')?.value||'').trim());
  document.querySelectorAll('[data-w]').forEach(i=>b.set(i.dataset.w,i.value));
  const saved=await api('/api/settings',{method:'POST',headers:H,body:b.toString()});
  if(saved&&saved.theme)settings=saved;
  refreshDiscordStatus(); if(settings.discord_rpc)syncPresence(true);
  applyTheme(theme);applyCustom();setNoAd($('#s_no_ad_mode').checked);
  setStatus('Saved.',true);
 }catch(e){ setStatus('Save failed: '+(e&&e.message||e),false); }
}
function setStatus(msg,ok){ const el=document.getElementById('saveStatus'); if(el){ el.textContent=msg; el.style.color=ok?'var(--accent)':'#e5484d'; } }
// Appearance is cached on THIS device instantly — no login, no server needed. (Settings Save still syncs it to your cloud account.)
function persistAppearanceLocal(sourceId){ const g=id=>document.getElementById(id); try{
  const theme=g('s_theme')?.value; if(theme){ localStorage.setItem('relax.theme',theme); applyTheme(theme); }
  const pairs=[['s_glass','relax.glass','checked'],['s_3d','relax.3d','checked'],['s_glass_blur','relax.glass_blur','value'],['s_glass_alpha','relax.glass_alpha','value'],['s_glass_sat','relax.glass_sat','value'],['s_tilt','relax.tilt','value'],['s_perspective','relax.perspective','value'],['s_shadow','relax.shadow','value'],['s_motion','relax.motion','value'],['s_radius','relax.radius','value'],['s_density','relax.density','value'],['s_font_scale','relax.font','value'],['s_sidebar_w','relax.sidebar','value'],['s_spacing','relax.spacing','value'],['s_font_family','relax.font_family','value'],['s_compact_player','relax.compact_player','checked'],['s_hide_covers','relax.hide_covers','checked'],['s_reduce_motion','relax.reduce_motion','checked']];
  for(const [id,key,kind] of pairs){ const el=g(id); if(!el)continue; localStorage.setItem(key, kind==='checked'?(el.checked?'1':'0'):el.value); }
  const colorIds=['s_accent','s_bg','s_card','s_text','s_muted','s_accent2','s_line'];
  if(sourceId&&colorIds.includes(sourceId)){ for(const id of colorIds){ const el=g(id); if(el)localStorage.setItem('relax.'+id.slice(2),el.value); } localStorage.setItem('relax.customColors','1'); }
  applyCustom();
}catch(e){} }

// ---------- presets (quality + SmartRank + appearance) ----------
function setField(id,val){ const el=document.getElementById(id); if(!el)return; if(el.type==='checkbox')el.checked=!!val; else el.value=val; }
function setWeights(w){ document.querySelectorAll('[data-w]').forEach(i=>{ if(w[i.dataset.w.replace('w_','')]!==undefined) i.value=w[i.dataset.w.replace('w_','')]; }); }

function applyQualityPreset(name){
  const P={
    'data-saver':{max_quality:false,preferred_quality:'lossy96',network_mode:'data-saver',reduced_data:true},
    'balanced':{max_quality:false,preferred_quality:'lossy320',network_mode:'auto',reduced_data:false},
    'high':{max_quality:true,preferred_quality:'lossless',network_mode:'wifi-only',reduced_data:false},
    'lossless':{max_quality:true,preferred_quality:'hires',network_mode:'wifi-only',reduced_data:false},
    'auto':{max_quality:false,preferred_quality:'lossy320',network_mode:'auto',reduced_data:false},
  }[name]||{}; 
  setField('s_max_quality',P.max_quality);setField('s_preferred_quality',P.preferred_quality||'lossy320');setField('s_network_mode',P.network_mode||'auto');setField('s_reduced_data',P.reduced_data);
  saveSettings({storeColors:false});
}
function applyRankPreset(name){
  const B={recency:1,frequency:0.6,like:1.5,skip:1.2,artist_affinity:1,genre_affinity:0.7,time_of_day:0.5,session_momentum:0.8,no_ad_bonus:0.6,quality_bonus:0.3,diversity_penalty:0.8,max_per_artist_window:2,half_life_secs:604800};
  const P={
    'balanced':{...B},
    'familiar':{...B,recency:1.4,frequency:1.2,like:2.0,skip:1.5,diversity_penalty:0.4,max_per_artist_window:3,novelty:0},
    'discover':{...B,recency:0.3,frequency:0.2,like:0.8,diversity_penalty:1.6,max_per_artist_window:1,session_momentum:0.4},
    'fresh':{...B,recency:0.2,frequency:0.1,time_of_day:0.2,session_momentum:0.3,half_life_secs:86400},
    'noad':{...B,no_ad_bonus:2.0,quality_bonus:0.8},
  }[name]||B;
  setWeights(P);saveSettings({storeColors:false});
}
function applyLookPreset(name){
  const P={
    'clean':{theme:'light',glass:false,d3:false},
    'corporate':{theme:'corporate',glass:false,d3:false},
    'glass3d':{theme:'liquid-glass',glass:true,d3:true},
    'oled':{theme:'oled',glass:false,d3:false},
    'contrast':{theme:'high-contrast',glass:false,d3:false},
    'green':{theme:'green',glass:false,d3:false},
  }[name]||{};
  const theme=P.theme||$('#s_theme').value;
  setField('s_theme',theme);setField('s_glass',!!P.glass);setField('s_3d',!!P.d3);
  // reset custom color overrides so the chosen theme is visible
  ['accent','bg','card','text','muted','accent2','line'].forEach(k=>localStorage.removeItem('relax.'+k));localStorage.removeItem('relax.customColors');
  localStorage.setItem('relax.theme',theme);localStorage.setItem('relax.glass',P.glass?'1':'0');localStorage.setItem('relax.3d',P.d3?'1':'0');
  applyTheme(theme);applyCustom();
  // persist non-color + theme to server (do NOT re-store colors)
  saveSettings({storeColors:false});
}
async function setNoAd(on){ settings.no_ad_mode=on;$('#noAdBtn').classList.toggle('on',on);await api('/api/no-ad',{method:'POST',headers:H,body:'on='+on});loadForYou('foryou'); }

// ---------- profile customization (cloud account's profile, in Settings → Cloud) ----------
async function loadCloudProfile(){
  const u=localStorage.getItem('relax.cloud'); const hint=document.getElementById('profileHint');
  if(!u){ if(hint)hint.textContent='Log in above, then make it yours. Saved to your cloud account.'; return; }
  if(hint)hint.textContent='Signed in as @'+u+'. Changes save to your cloud account.';
  const p=await api('/api/profile?user='+encodeURIComponent(u));
  if(p&&p.username)applyProfile(p);
}
async function saveCloudProfile(){
  const u=localStorage.getItem('relax.cloud');
  if(!u){ notify('Log in to your cloud account first, then save your profile.',false); return; }
  const accent=document.getElementById('p_accent')?.value||'#0b7d6b';
  const body=form({username:u,display_name:document.getElementById('p_display')?.value||'',bio:document.getElementById('p_bio')?.value||'',accent,avatar:document.getElementById('p_avatar')?.value||'',theme:document.documentElement.getAttribute('data-theme')||'dark'});
  const r=await api('/api/profile',{method:'POST',headers:H,body});
  if(r&&r.username){ applyAccent(accent); localStorage.setItem('relax.accent',accent); notify('Profile saved to your cloud account. It will be restored whenever you log in.'); loadCloudProfile(); }
  else notify((r&&r.error)||'Could not save profile.',false);
}

// ---------- cloud login (no verification) + sync ----------
function cloudStatus(){ const el=document.getElementById('cloudStatus'); const u=localStorage.getItem('relax.cloud'); if(el)el.textContent=u?('Signed in as @'+u+' — your profile and sync follow you.'):'Not signed in. Create a cloud account or log in.'; loadCloudProfile(); }
async function cloudRegister(){ const u=$('#cu').value.trim(),p=$('#cp').value; const r=await api('/api/cloud/register',{method:'POST',headers:H,body:form({username:u,password:p})}); if(r.username){currentUser=u;localStorage.setItem('relax.cloud',u);localStorage.setItem('relax.cloud_pass',p);cloudStatus();notify('Cloud account created — that\'s your one account for everything.');}else notify(r.error||'failed',false); }
async function cloudLogin(){ const u=$('#cu').value.trim(),p=$('#cp').value; const r=await api('/api/cloud/login',{method:'POST',headers:H,body:form({username:u,password:p})}); if(r.username){currentUser=u;localStorage.setItem('relax.cloud',u);localStorage.setItem('relax.cloud_pass',p);cloudStatus();await reconnectAll();applyProfile(await api('/api/profile?user='+encodeURIComponent(u)));const sb=await api('/api/cloud/supabase/status');if(sb&&sb.configured){await supabaseSyncDown(true);}notify('Logged in. Your profile + saved connections restored'+(sb&&sb.configured?' (incl. Supabase)':'')+'.');loadConnections();}else notify(r.error||'failed',false); }
function applyProfile(p){ if(!p||!p.username)return; const set=(id,v)=>{const d=document.getElementById(id);if(d&&v)d.value=v;}; set('p_display',p.display_name); set('p_bio',p.bio); set('p_avatar',p.avatar); if(p.theme){applyTheme(p.theme);localStorage.setItem('relax.theme',p.theme);} if(p.accent){applyAccent(p.accent);localStorage.setItem('relax.accent',p.accent);const c=document.getElementById('p_accent');if(c&&/^#[0-9a-fA-F]{6}$/.test(p.accent))c.value=p.accent;} }
function cloudLogout(){ currentUser=''; localStorage.removeItem('relax.cloud');localStorage.removeItem('relax.cloud_pass');cloudStatus(); }
async function cloudSyncUp(){
  const u=localStorage.getItem('relax.cloud'),p=localStorage.getItem('relax.cloud_pass'); if(!u||!p){notify('Cloud login first.',false);return;}
  const settings=await api('/api/settings');
  const push=async(kind,data)=>api('/api/sync/push',{method:'POST',headers:H,body:form({user:u,password:p,kind,data:JSON.stringify(data)})});
  await push('settings',settings); await push('preferences',{theme:settings.theme,local_music_dir:settings.local_music_dir,no_ad_mode:settings.no_ad_mode,auto_routing:settings.auto_routing});
  await push('algorithm',{weights:settings.weights,note:'SmartRank weights; history synced separately'});
  // sync history summary
  const recents=await api('/api/recents'); await push('history',recents);
  const favs=await api('/api/favorites'); await push('favorites',favs);
  const profile=await api('/api/profile?user='+encodeURIComponent(u)); await push('profile',profile);
  const conns=await api('/api/connections?user='+encodeURIComponent(u)); await push('connections',conns);
  notify('Synced up: profile + connections + settings + preferences + algorithm + history + favorites.'); }
async function cloudSyncDown(){
  const u=localStorage.getItem('relax.cloud'),p=localStorage.getItem('relax.cloud_pass'); if(!u||!p){notify('Cloud login first.',false);return;}
  const r=await api('/api/sync/pull?user='+encodeURIComponent(u)+'&password='+encodeURIComponent(p)+'&kind=settings');
  if(r&&r.ok&&r.data){ try{ const s=JSON.parse(r.data); // apply safe subset
      const b=new URLSearchParams(); ['theme','no_ad_mode','auto_routing','max_quality','preferred_quality','network_mode','reduced_data','cache_enabled','local_music_dir'].forEach(k=>{ if(s[k]!==undefined)b.set(k,String(s[k])); }); if(s.weights){ for(const[k,v] of Object.entries(s.weights)) b.set('w_'+k,String(v)); }
      await api('/api/settings',{method:'POST',headers:H,body:b.toString()}); applyTheme(s.theme||'dark'); notify('Synced down settings + algorithm.'); }catch(e){notify('No synced settings.',false);} } else notify('No synced data.',false); }

// ---------- Supabase sync (real; talks to YOUR project) ----------
async function saveSupabase(){
  const id=(document.getElementById('sb_id')?.value||'').trim();
  const st=document.getElementById('sbStatus');
  if(!id){ if(st)st.textContent='Paste your Supabase Project ID first (owner setup).'; return; }
  const r=await api('/api/cloud/supabase/config',{method:'POST',headers:H,body:form({id})});
  if(!r||!r.saved){ if(st)st.textContent='Could not save ID: '+((r&&r.error)||'unknown'); return; }
  if(st)st.textContent='ID saved. Checking…';
  const t=await api('/api/cloud/supabase/test',{method:'POST',headers:H});
  if(st)st.textContent=(t&&t.ok)?'Connected to your Supabase. Sync up/down now reaches every device.':'Saved. '+((t&&(t.detail||t.error))||'Sync will use this server until setup is complete.');
}
async function supabasePushKind(kind,data){
  const u=localStorage.getItem('relax.cloud')||currentUser;
  if(!u)return {ok:false,error:'login first'};
  return api('/api/cloud/supabase/push',{method:'POST',headers:H,body:form({user:u,kind,data:JSON.stringify(data)})});
}
async function supabaseSyncUp(){
  const u=localStorage.getItem('relax.cloud')||currentUser;
  if(!u){notify('Cloud login first.',false);return;}
  const st=document.getElementById('sbStatus');
  const settings=await api('/api/settings');
  const kinds=[
    ['settings',settings],
    ['preferences',{theme:settings.theme,local_music_dir:settings.local_music_dir,no_ad_mode:settings.no_ad_mode,auto_routing:settings.auto_routing}],
    ['algorithm',{weights:settings.weights}],
    ['profile',await api('/api/profile?user='+encodeURIComponent(u))],
    ['connections',await api('/api/connections?user='+encodeURIComponent(u))],
    ['favorites',await api('/api/favorites')],
    ['follows',await api('/api/follows')],
    ['history',await api('/api/recents')]
  ];
  let ok=0,bad=0;
  for(const [k,d] of kinds){ const r=await supabasePushKind(k,d); if(r&&r.ok)ok++; else bad++; }
  const msg='Cloud sync up: '+ok+' ok, '+bad+' failed.'+(bad?' (Owner: check the Project ID setup in this card.)':'');
  if(st)st.textContent=msg; else notify(msg,bad===0);
}
async function supabaseSyncDown(silent){
  const u=localStorage.getItem('relax.cloud')||currentUser;
  if(!u){notify('Cloud login first.',false);return;}
  const st=document.getElementById('sbStatus');
  let applied=0;
  const s=await api('/api/cloud/supabase/pull?user='+encodeURIComponent(u)+'&kind=settings');
  if(s&&s.ok&&s.data){ try{ const obj=JSON.parse(s.data); const b=new URLSearchParams(); ['theme','no_ad_mode','auto_routing','max_quality','preferred_quality','network_mode','reduced_data','cache_enabled','local_music_dir'].forEach(k=>{ if(obj[k]!==undefined)b.set(k,String(obj[k])); }); if(obj.weights){ for(const[k,v] of Object.entries(obj.weights)) b.set('w_'+k,String(v)); } await api('/api/settings',{method:'POST',headers:H,body:b.toString()}); if(obj.theme)applyTheme(obj.theme); applied++; }catch(e){} }
  const pr=await api('/api/cloud/supabase/pull?user='+encodeURIComponent(u)+'&kind=profile');
  if(pr&&pr.ok&&pr.data){ try{ const p=JSON.parse(pr.data); applyProfile(p); if(p.accent)applyAccent(p.accent); await api('/api/profile',{method:'POST',headers:H,body:form({username:u,display_name:p.display_name||'',bio:p.bio||'',accent:p.accent||'#0b7d6b',avatar:p.avatar||'',theme:p.theme||''})}); applied++; }catch(e){} }
  const cn=await api('/api/cloud/supabase/pull?user='+encodeURIComponent(u)+'&kind=connections');
  if(cn&&cn.ok&&cn.data){ try{ const list=JSON.parse(cn.data); await api('/api/connections/set',{method:'POST',headers:H,body:form({user:u,list:JSON.stringify(list)})}); await reconnectAll(); applied++; }catch(e){} }
  const fl=await api('/api/cloud/supabase/pull?user='+encodeURIComponent(u)+'&kind=follows');
  if(fl&&fl.ok&&fl.data){ try{ const list=JSON.parse(fl.data); await api('/api/follows/set',{method:'POST',headers:H,body:form({names:JSON.stringify(Array.isArray(list)?list:[])})}); await loadFollows(); applied++; }catch(e){} }
  const msg='Cloud sync down: applied '+applied+' bundle(s).';
  if(st)st.textContent=msg;
  if(!silent){ notify(msg,applied>0); loadSettingsUI(); loadConnections(); }
}

// ---------- provider connections (non-tech, in-app, actually works) ----------
let radioPresets=[], radioStations=[];
async function loadConnections(){
  const el=document.getElementById('connections'); if(!el)return;
  const user=localStorage.getItem('relax.cloud')||currentUser||'';
  const [d, saved, stations, presets] = await Promise.all([
    api('/api/providers/connect'),
    user?api('/api/connections?user='+encodeURIComponent(user)):Promise.resolve([]),
    api('/api/radio'),
    api('/api/radio/presets')
  ]);
  const list=Array.isArray(d)?d:[];
  const savedSet=new Set(Array.isArray(saved)?saved:[]);
  radioPresets=Array.isArray(presets)?presets:[];
  radioStations=Array.isArray(stations)?stations:[];

  const easyBits=[
    `<button class="chip" onclick="go('search');const p=document.getElementById('qProvider');if(p)p.value='ytmusic';const q=document.getElementById('q');if(q)q.focus();">YouTube Music <span class="muted small">no key needed</span></button>`,
    `<button class="chip" onclick="go('search');const p=document.getElementById('qProvider');if(p)p.value='soundcloud';const q=document.getElementById('q');if(q)q.focus();">SoundCloud <span class="muted small">no key needed</span></button>`,
    `<button class="chip" onclick="testProvider('local')">Local folder <span class="muted small">check</span></button>`,
    `<button class="chip" onclick="testProvider('radio')">Radio &amp; streams <span class="muted small">${radioStations.length} saved</span></button>`,
    `<button class="chip" onclick="go('search');const p=document.getElementById('qProvider');if(p)p.value='archive';const q=document.getElementById('q');if(q)q.focus();">Internet Archive <span class="muted small">free legal</span></button>`
  ].join('');
  const presetChips=radioPresets.map((r,i)=>`<button class="chip" title="${esc(r.genre)}" onclick="addRadioPreset(${i})">${esc(r.name)}</button>`).join('')||'<span class="muted small">Presets need the app server.</span>';
  const stationRows=radioStations.length?radioStations.map(s=>`<div class="item"><div class="meta"><div class="t">${esc(s.name)} <span class="tag ${s.ad_free?'free':''}">${s.ad_free?'commercial-free':'radio'}</span></div><div class="a">${esc(s.genre)}</div><div class="small muted" style="word-break:break-all">${esc(s.url)}</div></div><button class="primary" onclick="playRadio('${esc(s.id)}')">Play</button><button class="ghost" onclick="removeRadio('${esc(s.id)}')">Remove</button></div>`).join(''):'<p class="muted small">No stations yet — add a preset or paste a stream URL below.</p>';

  const quickConnect=['ytmusic','soundcloud','spotify','amazon'].map(pid=>{
    const label=pid==='ytmusic'?'Connect YouTube Music':pid==='soundcloud'?'Connect SoundCloud':pid==='spotify'?'Connect Spotify':'Connect Amazon';
    return `<button class="chip" onclick="document.getElementById('providerCard_${pid}')?.scrollIntoView({behavior:'smooth',block:'center'});oauthLogin('${pid}')">${label}</button>`;
  }).join('');
  const acct=list.filter(p=>['spotify','soundcloud','amazon','generic','ytmusic'].includes(p.provider)).map(p=>{
    const on=savedSet.has(p.provider)||p.configured;
    const signed=!!p.oauth_connected;
    const tag=signed?'<span class="tag free">signed in</span>':(p.oauth_token_expired?'<span class="tag">sign-in expired — log in again</span>':(on?'<span class="tag free">ready</span>':((p.provider==='ytmusic'||p.provider==='soundcloud')?'<span class="tag free">works without sign-in</span>':(p.provider==='generic'?'<span class="tag">key needed</span>':'<span class="tag">sign-in needed</span>'))));
    let fields='';
    if(p.provider==='generic'){
      fields=`<div class="row"><input type="password" id="key_${p.provider}" placeholder="Paste ${esc(p.name)} app key (stays on this device)" style="max-width:340px"></div>`;
    } else {
      const apiKeyRow=p.provider==='ytmusic'?`<div class="row"><input type="password" id="apikey_ytmusic" placeholder="YouTube API key (easiest — optional)" style="max-width:320px"></div>`:'';
      const summaryTxt=p.has_client_id?'App keys saved on this device — tap to change them':'Developer setup (owner only — most people never need this)';
      fields=`<details id="setup_${p.provider}" style="margin-top:4px"><summary class="small muted"><b>${summaryTxt}</b></summary>`
        +`<ol class="small muted" style="margin:6px 0 6px 18px;padding:0">${setupStepsHtml(p.provider)}</ol>`
        +apiKeyRow
        +`<div class="row"><input type="text" id="cid_${p.provider}" placeholder="${esc(p.name)} Client ID" style="max-width:210px"><input type="password" id="csec_${p.provider}" placeholder="Client Secret" style="max-width:180px"></div>`
        +`<div class="row"><button class="ghost" onclick="doConnect('${p.provider}')">Save keys</button></div>`
        +`<div class="small muted" style="margin-top:4px">Redirect URI: <code id="redir_${p.provider}" style="word-break:break-all">${esc(p.redirect_uri||'')}</code> <button class="ghost" type="button" onclick="copyRedirect('${p.provider}')">Copy</button></div>`
        +`</details>`
        +`<div class="small muted" style="margin-top:4px">Sign-in opens in your Windows default browser (${esc(p.default_browser||'default browser')}) and Relax detects completion automatically.</div>`
        +`<div class="small muted" style="margin-top:6px">After approving sign-in, if Relax did not finish automatically, paste the full callback URL here:</div><div class="row" style="margin-top:4px"><input type="text" id="cb_${p.provider}" placeholder="Paste callback URL (…/oauth/callback/…?code=…&state=…)" style="max-width:380px"><button class="ghost" onclick="oauthFinish('${p.provider}')">Finish login</button></div>`
        +`<div id="oauthmsg_${p.provider}" class="small muted" style="margin-top:4px"></div>`;
    }
    const loginBtn=p.oauth_login?`<button class="primary" onclick="oauthLogin('${p.provider}')">${esc(oauthLoginLabel(p.provider))}</button>`:'';
    const refreshBtn=signed?`<button class="ghost" onclick="oauthRefresh('${p.provider}')">Refresh token</button>`:'';
    return `<div class="item" id="providerCard_${p.provider}"><div class="meta"><div class="t">${esc(p.name)} ${tag}</div><div class="small muted" style="margin-top:4px">${esc(easyHint(p))}</div>${fields}</div><div style="display:flex;flex-direction:column;gap:4px">${p.provider==='generic'?`<button class="primary" onclick="doConnect('${p.provider}')">Save keys</button>`:''}${loginBtn}<button class="ghost" onclick="testProvider('${p.provider}')">Test</button>${refreshBtn}${(on||signed)?`<button class="ghost" onclick="disconnectProvider('${p.provider}')">Disconnect</button>`:''}</div></div>`;
  }).join('');

  el.innerHTML=`
    <div style="margin-bottom:10px">
      <h4 class="small">Step 1 — Add a source (no keys needed)</h4>
      <div class="chips">${easyBits}</div>
      <h4 class="small" style="margin-top:12px">Commercial-free radio (SomaFM) — no keys, no ads</h4>
      <div class="chips">${presetChips}</div>
      <div class="row" style="margin-top:8px"><input type="text" id="radio_name" placeholder="Station name" style="max-width:170px"><input type="text" id="radio_url" placeholder="…or paste any public audio stream URL (.mp3 / .pls / .m3u)" style="max-width:430px"><button class="primary" onclick="addRadioCustom()">Add &amp; play</button></div>
      <div id="radioHint" class="small muted"></div>
      <h4 class="small" style="margin-top:12px">Your stations</h4>
      <div class="list">${stationRows}</div>
    </div>
    <div style="border-top:1px solid var(--line);padding-top:10px">
      <h4 class="small">Step 2 — Connect your own accounts (optional; needs your app keys)</h4>
      <p class="muted small">Signing in is optional — SoundCloud and YouTube Music already work with no account. To sign in: press <b>Login</b>, approve in the window that opens, done. The first time only, a provider may need a free developer app key — follow the numbered steps under that provider once, then it’s one-click forever. Keys stay <b>on this device only</b>. If sign-in doesn’t finish by itself, paste the callback URL into the field under that provider. YouTube plays via its official embed; Amazon sign-in proves your account but Amazon Music's catalog API stays restricted. <b>Spotify can search but cannot stream raw audio</b> (needs Spotify's own player + your Premium). Provider ads <b>cannot be removed</b>.</p>
      <div class="chips" style="margin:8px 0">${quickConnect}</div>
      <div class="list">${acct}</div>
    </div>`;
}
function setupStepsHtml(provider){
  const dev={
    spotify:['https://developer.spotify.com/dashboard','Spotify developer dashboard'],
    soundcloud:['https://soundcloud.com/you/apps','SoundCloud “Your apps” page'],
    ytmusic:['https://console.cloud.google.com/apis/credentials','Google Cloud credentials page'],
    amazon:['https://developer.amazon.com/apps-and-services/console','Amazon developer console'],
  }[provider]||['https://example.com','developer page'];
  const link=`<a href="${dev[0]}" target="_blank" rel="noopener">${dev[1]}</a>`;
  if(provider==='ytmusic')return `<li>Open ${link} (create or pick a project first), then enable <b>YouTube Data API v3</b>.</li><li>Create an OAuth client ID (Web application) and add the Redirect URI below.</li><li>Copy the Client ID + Secret here, press <b>Save keys</b>, then <b>Login with Google</b> — after that it’s one-click.</li>`;
  if(provider==='amazon')return `<li>Open ${link} and create an app with <b>Login with Amazon</b> (make a security profile).</li><li>Add the Redirect URI below to that security profile.</li><li>Copy its Client ID + Secret here, press <b>Save keys</b>, then <b>Login with Amazon</b>.</li>`;
  const keyBits=provider==='spotify'?'Copy the Client ID here (add the Secret too if your app gave you one)':'Copy the Client ID + Client Secret here';
  return `<li>Open ${link} and create a free app (any name you like).</li><li>In the app settings, add the Redirect URI below.</li><li>${keyBits}, press <b>Save keys</b>, then <b>${esc(oauthLoginLabel(provider))}</b> — after that it’s one-click.</li>`;
}
async function copyRedirect(provider){
  const el=document.getElementById('redir_'+provider);
  const txt=el?el.textContent.trim():'';
  try{ await navigator.clipboard.writeText(txt); setProviderMsg(provider,'Redirect URI copied — paste it into your app settings.',true); }
  catch(e){ setProviderMsg(provider,'Copy this Redirect URI into your app settings: '+txt,false); }
}
function easyHint(p){
  if(p.provider==='spotify')return 'Optional sign-in. You can also paste any Spotify link into search — it just plays, no sign-in needed.';
  if(p.provider==='soundcloud')return 'SoundCloud search + playback already work with NO keys (public SoundCloud search). To also sign in your own account: paste your SoundCloud Client ID + Secret, press Save keys, add the redirect URI below in your SoundCloud app, then Login with SoundCloud. Streaming still depends on each track\'s permission.';
  if(p.provider==='amazon')return 'Optional sign-in only — Amazon Music playback stays restricted (no public API for players like Relax).';
  if(p.provider==='local')return 'Set a folder in Settings → Local music, then press Test. Always works, no keys.';
  if(p.provider==='radio')return 'Pick a commercial-free preset or paste any public stream URL. Plays instantly, no keys.';
  if(p.provider==='archive')return 'Choose "Internet Archive" in the search bar for public-domain / Creative Commons music. Legal and ad-free; many tracks downloadable. Needs network.';
  if(p.provider==='podcast')return 'Choose "Podcasts" in the search bar and search any show or topic. Episodes play instantly; creators\' baked-in ads may remain. Needs network.';
  if(p.provider==='ytmusic')return 'Works with NO key and NO sign-in. Sign-in (or the optional API key above) only improves search quality.';
  if(p.provider==='demo')return 'Built-in demo library. No setup.';
  return 'Connect via the provider\'s official API + your key.';
}
function setProviderMsg(provider,msg,ok){
  const el=document.getElementById('oauthmsg_'+provider);
  if(el){ el.textContent=msg||''; el.style.color=ok?'var(--accent)':'#e5484d'; }
}
function oauthLoginLabel(provider){
  if(provider==='spotify')return 'Login with Spotify';
  if(provider==='soundcloud')return 'Login with SoundCloud';
  if(provider==='ytmusic')return 'Login with Google';
  if(provider==='amazon')return 'Login with Amazon';
  return 'Login';
}
async function addRadioPreset(i){ const r=radioPresets[i]; if(!r)return; const res=await api('/api/radio/add',{method:'POST',headers:H,body:form({name:r.name,url:r.url})}); if(res&&res.id){ setStatus('Added '+res.name,true); await loadConnections(); playRadio(res.id); } else { setStatus((res&&res.error)||'Could not add station',false); } }
async function addRadioCustom(){ const name=document.getElementById('radio_name').value.trim()||'My station'; const url=document.getElementById('radio_url').value.trim(); const hint=document.getElementById('radioHint'); if(!url){ if(hint)hint.textContent='Paste a stream URL first.'; return; } const res=await api('/api/radio/add',{method:'POST',headers:H,body:form({name,url})}); if(res&&res.id){ if(hint)hint.textContent='Added — playing '+res.name; await loadConnections(); playRadio(res.id); } else if(hint){ hint.textContent=(res&&res.error)||'Could not add (check URL / network).'; } }
function playRadio(id){ const s=radioStations.find(x=>x.id===id); if(!s){ return; } playTrack({id:s.id,title:s.name,artist:'Live radio',album:s.genre||'Radio',genre:s.genre||'Radio',provider:'radio',source:'Radio',ad_free:!!s.ad_free,cache_allowed:false,duration_ms:0,isrc:''}); }
async function removeRadio(id){ await api('/api/radio/remove',{method:'POST',headers:H,body:form({id})}); await loadConnections(); }
async function doConnect(provider,silent){
  const user=localStorage.getItem('relax.cloud')||currentUser||'guest';
  const keyEl=document.getElementById('key_'+provider);
  const cidEl=document.getElementById('cid_'+provider);
  const csecEl=document.getElementById('csec_'+provider);
  const apiKeyEl=document.getElementById('apikey_'+provider);
  const body={user,provider,key:keyEl?keyEl.value.trim():'',client_id:cidEl?cidEl.value.trim():'',client_secret:csecEl?csecEl.value.trim():'',api_key:apiKeyEl?apiKeyEl.value.trim():''};
  const r=await api('/api/connect/provider',{method:'POST',headers:H,body:form(body)});
  if(keyEl)keyEl.value=''; if(cidEl)cidEl.value=''; if(csecEl)csecEl.value=''; if(apiKeyEl)apiKeyEl.value='';
  if(r&&r.saved){ if(!silent){ setStatus('Saved '+(r.name||provider)+' keys on this device. '+(r.note||''),true); setProviderMsg(provider,'Keys saved on this device. '+(r.note||''),true); } if(!silent)loadConnections(); }
  else if(!silent){ const emsg='Could not save keys: '+((r&&r.error)||'unknown error'); setStatus(emsg,false); setProviderMsg(provider,emsg,false); }
  return r;
}
function setProviderMsgHtml(provider,html,ok){
  const el=document.getElementById('oauthmsg_'+provider);
  if(el){ el.innerHTML=html; el.style.color=ok?'var(--accent)':'#e5484d'; }
}
function startOauthPoll(provider){
  const key='__relaxOauthPoll_'+provider;
  if(window[key])clearInterval(window[key]);
  let tries=0;
  window[key]=setInterval(async()=>{
    tries++;
    if(tries>90){ clearInterval(window[key]); return; } // ~3 minutes
    try{
      const st=await api('/api/oauth/status?provider='+encodeURIComponent(provider));
      if(st&&st.oauth_connected){
        clearInterval(window[key]);
        notify('Signed in — provider connected.');
        await loadConnections();
        setProviderMsg(provider,'Signed in automatically — your account is connected on this device. Press Test to verify.',true);
      }
    }catch(e){}
  },2000);
}
window.addEventListener('message',e=>{
  if(e.origin===location.origin&&e.data&&e.data.type==='relax-oauth-done'){
    loadConnections();
    if(e.data.status==='done')notify('Provider signed in — connected.');
  }
});
async function oauthLogin(provider){
  window.addEventListener('focus',()=>loadConnections(),{once:true});
  // Open the popup tab SYNCHRONOUSLY in the click handler so popup blockers allow it;
  // we navigate it to the provider sign-in page below; if no popup is available
  // (desktop shell / blocked), the server opens the system browser instead.
  let popup=null;
  try{ popup=window.open('about:blank','_blank'); }catch(e){ popup=null; }
  const closePopup=()=>{ try{ if(popup&&!popup.closed)popup.close(); }catch(e){} };
  setProviderMsg(provider,'Opening sign-in for '+oauthLoginLabel(provider)+'… approve it in the new window/tab, then come back here and press Test. If no window opens, use “Paste the callback URL” below after approving in any browser tab.',true);
  try{
    const saved=await doConnect(provider,true);
    if(saved&&saved.error&&!saved.saved){ closePopup(); setProviderMsg(provider,'Could not save keys: '+saved.error,false); return; }
    // If we got a usable popup tab, tell the server NOT to also spawn the system browser:
    // the popup is the window the user sees. No popup (desktop shell / blocked) -> server
    // opens the system browser instead. Never close a successfully navigated popup.
    const r=await api('/api/oauth/open',{method:'POST',headers:H,body:form({provider,nowindow:popup?'1':''})});
    if(r&&r.ok&&r.auth_url){
      const link=`<a href="${esc(r.auth_url)}" target="_blank" rel="noopener"><b>Open ${esc(oauthLoginLabel(provider))} sign-in page</b></a>`;
      let navigated=false;
      if(popup){ try{ popup.location.href=r.auth_url; navigated=!popup.closed; }catch(e){ navigated=false; } }
      if(navigated){
        setProviderMsgHtml(provider,'Approve sign-in in the new tab that just opened, then return here and press Test. Redirect URI: '+esc(r.redirect_uri||'')+' · '+link,true);
      } else if(r.opened){
        setProviderMsgHtml(provider,'Sign-in opened in your default browser. Approve it there, then return here and press Test. Redirect URI: '+esc(r.redirect_uri||'')+' · '+link,true);
      } else {
        setProviderMsgHtml(provider,'Click to open sign-in, approve there, then return here and press Test. Redirect URI: '+esc(r.redirect_uri||'')+' · '+link,true);
      }
      startOauthPoll(provider); // auto-detect completion (callback/postMessage/poll) — no manual paste needed in the normal flow
      setStatus('Provider sign-in opened. Approve it, then press Test. Redirect URI: '+(r.redirect_uri||''),true);
      notify('Provider sign-in opened — approve it, then come back here.');
    } else {
      closePopup();
      const setupEl=document.getElementById('setup_'+provider); if(setupEl)setupEl.open=true;
      const msg=(r&&r.error)||'Could not start login. Follow the one-time setup steps under this provider, press Save keys, then Login again.';
      setProviderMsg(provider,msg,false); setStatus(msg,false); notify(msg,false);
    }
  }catch(e){
    closePopup();
    setProviderMsg(provider,'Could not start login. Check your Client ID/Secret and network, then try again.',false);
    setStatus('Could not start login. Check your Client ID/Secret and network, then try again.',false);
  }
}
async function oauthFinish(provider){
  const el=document.getElementById('cb_'+provider);
  const val=el?el.value.trim():'';
  if(!val){ const m='Paste the full callback URL from your browser address bar first (it contains code=…&state=…).'; setStatus(m,false); setProviderMsg(provider,m,false); return; }
  const r=await api('/api/oauth/exchange',{method:'POST',headers:H,body:form({provider,callback_url:val})});
  if(r&&r.ok){ setStatus('Signed in — press Test to verify. Your refresh token is stored only on this device.',true); notify('Signed in. Press Test to verify.'); loadConnections(); }
  else { const msg=(r&&r.error)||'unknown error'; setStatus('Could not finish login: '+msg,false); setProviderMsg(provider,'Could not finish login: '+msg,false); notify('Could not finish login: '+msg,false); }
}
async function oauthRefresh(provider){
  const r=await api('/api/oauth/refresh',{method:'POST',headers:H,body:form({provider})});
  if(r&&r.ok){ setStatus('Token refreshed.',true); } else { setStatus('Refresh failed: '+((r&&r.error)||'unknown error')+'. Press Login again.',false); }
  loadConnections();
}
async function testProvider(provider){ setStatus('Testing…',true); const r=await api('/api/provider/test',{method:'POST',headers:H,body:form({provider}),signal:signalTimeout(60000)}); const msg=(r&&r.detail)||'no result (connection lost — is the app server running?)'; setStatus((r&&r.ok?'[OK] ':'[!] ')+msg, !!(r&&r.ok)); notify((r&&r.ok?'OK: ':'Not ready: ')+msg,!!(r&&r.ok)); await loadConnections(); }
async function disconnectProvider(provider){
  const user=localStorage.getItem('relax.cloud')||currentUser||'guest';
  if(['spotify','soundcloud','ytmusic','amazon'].includes(provider)){
    await api('/api/oauth/disconnect',{method:'POST',headers:H,body:form({user,provider})});
    setStatus('Signed out locally (token removed on this device). Saved app keys are kept so you can log in again quickly.',true);
  } else {
    await api('/api/disconnect',{method:'POST',headers:H,body:form({user,provider})});
  }
  loadConnections();
}
async function reconnectAll(){ const user=localStorage.getItem('relax.cloud')||currentUser; if(!user)return; await api('/api/reconnect',{method:'POST',headers:H,body:form({user})}); loadConnections(); }

// ---------- feedback (emails the owner when SMTP is configured on the server; always saved) ----------
async function sendFeedback(){
  const msg=document.getElementById('fb_message')?.value.trim()||''; const st=document.getElementById('fbStatus');
  if(!msg){ notify('Write a short message first.',false); return; }
  const r=await api('/api/feedback',{method:'POST',headers:H,body:form({name:document.getElementById('fb_name')?.value||'',email:document.getElementById('fb_email')?.value||'',rating:document.getElementById('fb_rating')?.value||'',message:msg})});
  if(r&&r.ok){ document.getElementById('fb_message').value=''; const note=r.delivered?'Feedback sent — thank you!':'Feedback saved — thank you!'; if(st)st.textContent=note; notify(note); }
  else { const err=(r&&r.error)||'unknown error'; if(st)st.textContent='Could not send yet: '+err; notify('Could not send feedback yet.',false); }
}

// ---------- 10-day trial popup (WinRAR-style: once per visit, only after day 10) ----------
function trialDays(){ const first=parseInt(localStorage.getItem('relax.first_run_unix')||'0'); if(!first)return 0; return Math.floor((Date.now()/1000-first)/86400); }
function maybeShowTrialPopup(){ if(settings.premium)return; if(trialDays()<10)return; if(sessionStorage.getItem('relax.trial_popup_shown'))return; const el=document.getElementById('trialPopup'); if(el)el.hidden=false; }
function trialDismiss(){ const el=document.getElementById('trialPopup'); if(el)el.hidden=true; sessionStorage.setItem('relax.trial_popup_shown','1'); }
function trialGoPremium(){ trialDismiss(); go('premium'); }

// ---------- premium + donate (honest scaffolds; everything free right now) ----------
async function renderPremium(){const i=await api('/api/premium');$('#premiumCard').innerHTML=`<p><b>Relax Premium — $0.10 one-time (lifetime)</b> · optional; everything's free right now.</p><p class="muted small">${esc(i.honesty||'')}</p><ul><li>Max-quality + no downgrade</li><li>Automatic routing</li><li>Strict No-Ad + ad-block</li><li>Larger/faster cache</li></ul><button class="primary" onclick="activatePremium()">Activate (scaffold)</button> <button class="ghost" onclick="go('donate')">Pay $0.10 in Bitcoin</button><p class="muted small">No real payment processed here — the Bitcoin button opens the payment page (wallet-to-wallet; Premium doesn't unlock automatically).</p>`; maybeShowTrialPopup(); }
async function activatePremium(){await api('/api/premium',{method:'POST',headers:H,body:'on=true'});notify('Scaffold. No real payment.');}
let btcPriceUsd=null;
async function renderDonate(){
  const d=await api('/api/donate');
  const addr=d.address||''; window.__btcAddress=addr;
  const uri='bitcoin:'+addr;
  const qr='https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data='+encodeURIComponent(uri);
  $('#donateCard').innerHTML=`
    <h3 style="margin-top:0">Support Relax with Bitcoin</h3>
    <p class="muted small">${esc(d.note||'Donations are separate from Premium.')}</p>
    <div class="row" style="align-items:flex-start;flex-wrap:wrap">
      <img id="btcQr" class="btc-qr" alt="Bitcoin payment QR code" src="${esc(qr)}" onerror="this.remove()">
      <div style="flex:1;min-width:260px">
        <label>Bitcoin address (${esc(d.network||'Bitcoin mainnet')})</label>
        <div class="row"><code id="btcAddr" class="addr-box">${esc(addr)}</code><button class="ghost" onclick="copyBtc()">Copy</button></div>
        <label>Amount (USD) <input type="number" id="donAmt" min="0" step="0.01" placeholder="5" style="max-width:140px" oninput="btcAmountChanged()"></label>
        <div class="chips">${[0.10,1,5,10].map(v=>`<button class="chip" onclick="btcPreset(${v})">$${v.toFixed(2)}</button>`).join('')}</div>
        <p class="muted small" id="btcConv">Enter an amount to build a payment link with the exact BTC total.</p>
        <div class="row"><a id="btcPayLink" class="primary" style="padding:9px 14px;border-radius:999px;text-decoration:none" href="${esc(uri)}">Open in wallet app</a></div>
        <p class="muted small"><b>Bitcoin payments can't be reversed</b> — please double-check the address before sending. QR image is generated by qrserver.com from this address. Donations don't unlock Premium automatically; everything in Relax is free either way.</p>
      </div>
    </div>`;
  loadBtcPrice();
}
async function loadBtcPrice(){
  if(btcPriceUsd)return btcPriceUsd;
  try{ const r=await fetch('https://api.coingecko.com/api/v3/simple/price?ids=bitcoin&vs_currencies=usd'); if(r.ok){ const j=await r.json(); if(j&&j.bitcoin&&j.bitcoin.usd)btcPriceUsd=+j.bitcoin.usd; } }catch(e){}
  if(btcPriceUsd)btcAmountChanged();
  return btcPriceUsd;
}
function btcUri(){
  const addr=window.__btcAddress||'';
  const usd=parseFloat(document.getElementById('donAmt')?.value||'0')||0;
  if(btcPriceUsd&&usd>0){ const btc=usd/btcPriceUsd; return {uri:`bitcoin:${addr}?amount=${btc.toFixed(8)}`,btc,usd}; }
  return {uri:`bitcoin:${addr}`,btc:0,usd};
}
function btcAmountChanged(){
  const {uri,btc,usd}=btcUri();
  const link=document.getElementById('btcPayLink'); if(link)link.href=uri;
  const qr=document.getElementById('btcQr'); if(qr)qr.src='https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data='+encodeURIComponent(uri);
  const c=document.getElementById('btcConv');
  if(c){ if(usd>0&&btc>0)c.textContent=`$${usd.toFixed(2)} ≈ ${btc.toFixed(8)} BTC (1 BTC ≈ $${Math.round(btcPriceUsd).toLocaleString()})`; else if(usd>0)c.textContent='Live BTC price unavailable right now — your wallet will let you enter the USD amount or convert it.'; else c.textContent='Enter an amount to build a payment link with the exact BTC total.'; }
}
function btcPreset(v){ const el=document.getElementById('donAmt'); if(el){ el.value=v; btcAmountChanged(); loadBtcPrice(); } }
async function copyBtc(){
  const a=window.__btcAddress||document.getElementById('btcAddr')?.textContent||'';
  if(!a)return;
  try{ await navigator.clipboard.writeText(a); }
  catch(e){ const ta=document.createElement('textarea'); ta.value=a; document.body.appendChild(ta); ta.select(); try{document.execCommand('copy');}catch(_){} ta.remove(); }
  notify('Bitcoin address copied.');
}
async function donate(){ await api('/api/donate',{method:'POST'}); }

// ---------- theme + accent + liquid glass customization ----------
const THEMES=['dark','light','liquid-glass','glass-light','corporate','green','midnight','oled','nord','dracula','rose','amber','mono','solarized','solarized-dark','high-contrast'];
const COLOR_VARS=['--bg','--card','--text','--muted','--line','--accent','--brand','--accent2','--card-border','--muted-bg','--glass-bg','--glass-border','--shadow-color'];
function clearInlineColors(){ const r=document.documentElement; COLOR_VARS.forEach(v=>r.style.removeProperty(v)); }
function applyTheme(t){ const root=document.documentElement; clearInlineColors(); root.setAttribute('data-theme', THEMES.includes(t)?t:'dark'); $('#themeBtn').innerHTML=(t==='light'||t==='glass-light'||t==='solarized')?icon('moon'):icon('sun'); }
function applyAccent(c){ document.documentElement.style.setProperty('--accent',c); document.documentElement.style.setProperty('--brand',c); }
function applyGlass(on){ document.documentElement.setAttribute('data-glass', on?'on':'off'); }
function apply3d(on){ document.documentElement.setAttribute('data-3d', on?'on':'off'); }
function setVar(name,val){ document.documentElement.style.setProperty(name,val); }
const FONT_FAMILIES={
  system:'ui-sans-serif,system-ui,-apple-system,"Segoe UI",Roboto,Helvetica,Arial,sans-serif',
  rounded:'ui-rounded,"SF Pro Rounded","Segoe UI",system-ui,sans-serif',
  serif:'ui-serif,Georgia,"Times New Roman",serif',
  mono:'ui-monospace,"Cascadia Mono",Consolas,"Courier New",monospace'
};
function applyCustom(){
  const root=document.documentElement;
  const customColors=localStorage.getItem('relax.customColors')==='1';
  // non-color customization always applies
  const set=(k,name,suf)=>{ const v=localStorage.getItem('relax.'+k); if(v!==null&&v!=='') setVar(name, v+(suf||'')); };
  set('radius','--radius','px'); set('density','--density'); set('font','--font-scale'); set('spacing','--spacing'); set('sidebar','--sidebar-w','px');
  set('glass_blur','--glass-blur','px'); set('glass_alpha','--glass-alpha'); set('glass_sat','--glass-saturate'); set('tilt','--tilt','deg'); set('perspective','--perspective','px'); set('shadow','--elevation'); set('motion','--motion','s');
  const ff=localStorage.getItem('relax.font_family');
  if(ff&&FONT_FAMILIES[ff])setVar('--ui-font',FONT_FAMILIES[ff]); else root.style.removeProperty('--ui-font');
  root.setAttribute('data-compact-player',localStorage.getItem('relax.compact_player')==='1'?'on':'off');
  root.setAttribute('data-hide-covers',localStorage.getItem('relax.hide_covers')==='1'?'on':'off');
  root.setAttribute('data-reduce-motion',localStorage.getItem('relax.reduce_motion')==='1'?'on':'off');
  // color customization ONLY when user explicitly saved custom colors; otherwise theme wins
  if(customColors){
    const acc=localStorage.getItem('relax.accent'); if(acc)applyAccent(acc);
    const bg=localStorage.getItem('relax.bg'); if(bg)setVar('--bg',bg);
    const card=localStorage.getItem('relax.card'); if(card)setVar('--card',card);
    const text=localStorage.getItem('relax.text'); if(text)setVar('--text',text);
    const muted=localStorage.getItem('relax.muted'); if(muted)setVar('--muted',muted);
    const accent2=localStorage.getItem('relax.accent2'); if(accent2)setVar('--accent2',accent2);
    const line=localStorage.getItem('relax.line'); if(line){ setVar('--line',line); setVar('--card-border',line); }
  }
  if(localStorage.getItem('relax.glass_alpha')) recomputeGlassBg();
  applyGlass(localStorage.getItem('relax.glass')==='1');
  apply3d(localStorage.getItem('relax.3d')==='1');
}
function recomputeGlassBg(){ const a=parseFloat(localStorage.getItem('relax.glass_alpha')||'0.55'); const t=document.documentElement.getAttribute('data-theme'); const dark=!['light','glass-light','solarized','rose','mono'].includes(t); setVar('--glass-bg', dark?`rgba(18,18,28,${a})`:`rgba(255,255,255,${a})`); }
function resetLook(){ ['accent','bg','card','text','muted','accent2','line','radius','density','font','spacing','sidebar','glass_blur','glass_alpha','glass_sat','glass','3d','tilt','perspective','shadow','motion','theme','customColors','font_family','compact_player','hide_covers','reduce_motion'].forEach(k=>localStorage.removeItem('relax.'+k)); location.reload(); }

// ---------- audio element wiring ----------
function handleTrackEnded(){
  if(repeat==='one'){
    if(embedActive){
      try{
        const f=document.getElementById('embedFrame');
        if(embedKind==='youtube'){ f.contentWindow.postMessage(JSON.stringify({event:'command',func:'seekTo',args:[0,true]}),'*'); if(embedPaused)embedTogglePlay(); }
        else if(embedKind==='soundcloud'){ f.contentWindow.postMessage(JSON.stringify({method:'seekTo',value:0}),'https://w.soundcloud.com'); if(embedPaused)embedTogglePlay(); }
        else if(embedKind==='spotify'){ openEmbed(lastEmbedSrc,lastEmbedTitle); }
      }catch(e){}
      return;
    }
    const a=audio(); a.currentTime=0; a.play(); return;
  }
  if(repeat==='all'){ playQueueAt(0); return; }
  if(index<queue.length-1){ next(); return; }
  upNext();
}
function installEmbedListener(){
  if(window.__relaxEmbedListener)return; window.__relaxEmbedListener=true;
  window.addEventListener('message',e=>{
    if(!embedActive||embedKind!=='youtube')return;
    let d=null; try{ d=typeof e.data==='string'?JSON.parse(e.data):e.data; }catch(err){ return; }
    if(d&&d.event==='onError'){
      // YouTube embed failed (blocked/unavailable/connection). Retry once on
      // the alternate embed host, then skip instead of sitting on an error.
      if(!window.__embedRetryAlt){
        const alt=lastEmbedSrc.includes('youtube-nocookie.com')
          ? lastEmbedSrc.replace('www.youtube-nocookie.com','www.youtube.com')
          : lastEmbedSrc.replace('https://www.youtube.com/embed/','https://www.youtube-nocookie.com/embed/');
        if(alt&&alt!==lastEmbedSrc){ openEmbed(alt,lastEmbedTitle); window.__embedRetryAlt=true; return; }
      }
      widgetMsg('YouTube could not play this video (blocked or unavailable) — skipping.');
      if(queue.length>1)next(); else { playing=false; $('#playBtn').innerHTML=icon('play'); }
      return;
    }
    if(d&&d.event==='onStateChange'&&d.info===0)handleTrackEnded();
  });
}
let scApiState=0,scBoundSrc='';
function ensureScApi(){
  try{
    const bind=()=>{
      const f=document.getElementById('embedFrame'); if(!f||!window.SC)return;
      const w=window.SC.Widget(f);
      w.bind(window.SC.Widget.Events.READY,()=>{
        if(scBoundSrc===lastEmbedSrc)return; scBoundSrc=lastEmbedSrc;
        w.bind(window.SC.Widget.Events.FINISH,()=>{ if(embedActive&&embedKind==='soundcloud')handleTrackEnded(); });
      });
    };
    if(window.SC){ bind(); return; }
    if(scApiState===1)return; scApiState=1;
    const s=document.createElement('script'); s.src='https://w.soundcloud.com/player/api.js';
    s.onload=()=>{ scApiState=2; bind(); }; s.onerror=()=>{ scApiState=0; };
    document.head.appendChild(s);
  }catch(e){}
}
function wireAudioElement(a){ const el=a||audio(); if(!el||el.dataset.relaxWired)return; el.dataset.relaxWired='1';
  el.addEventListener('ended',()=>{ handleTrackEnded(); });
  el.addEventListener('timeupdate',()=>{ if(el.duration){$('#seek').value=Math.floor(1000*el.currentTime/el.duration);$('#tCur').textContent=fmtTime(el.currentTime);$('#tDur').textContent=fmtTime(el.duration);} updateLyricsHighlight(el.currentTime); });
  el.addEventListener('play',()=>{playing=true;$('#playBtn').innerHTML=icon('pause');syncPresence(true);});
  el.addEventListener('pause',()=>{playing=false;$('#playBtn').innerHTML=icon('play');syncPresence(true);});
  el.addEventListener('seeked',()=>{syncPresence(true);});
  el.addEventListener('error',()=>{ if(hlsSession)return; if(el.getAttribute('src')){ playing=false;$('#playBtn').innerHTML=icon('play'); notify('Could not play this stream. It may be offline or blocking playback — try another source.',false); clearPresence(); } });
}
// hls.js playback with recovery: fatal network errors kick the loader, then force
// a fresh signed URL from /api/play?fresh=1 and resume at the same timestamp;
// media errors use hls.js's own decoder recovery; a watchdog catches silent stalls.
async function resolveFreshHls(t){
  try{
    const r=await api('/api/play',{method:'POST',headers:H,body:playBody(t)+'&fresh=1',signal:signalTimeout(15000)});
    const st=r&&r.stream?r.stream:null;
    return (st&&st.url)||'';
  }catch(e){ return ''; }
}
function startHls(t,url,resumeAt=0,opts={}){
  destroyHls();
  const a=audio();
  a.removeAttribute('crossorigin');
  if(a.getAttribute('src')){ try{ a.removeAttribute('src'); a.load(); }catch(e){} }
  const session={track:t,url,hls:null,freshTries:opts.freshTries||0,netTries:0,mediaTries:0,stallTries:0,recovering:false,manifestReady:false,lastTime:resumeAt||0,lastAdvance:Date.now(),watchdog:null,onTime:null,audio:a,startedReported:!!opts.started};
  hlsSession=session;
  const alive=()=>hlsSession===session;
  const finish=()=>{ if(session.startedReported)return; session.startedReported=true; prefetchNext(); loadForYou('foryou'); };
  const fallback=(msg)=>{
    if(!alive())return;
    destroyHls();
    if(t.provider==='soundcloud'&&/^\d+$/.test(String(t.id||''))){
      openEmbed(scWidgetUrl(t.id),t.title); playing=true; $('#playBtn').innerHTML=icon('pause');
      if(msg)notify(msg,true);
    } else {
      playing=false; $('#playBtn').innerHTML=icon('play');
      notify(msg||'Could not play this stream — it may be offline or blocked. Try another track.',false);
      clearPresence();
    }
  };
  const freshResolve=async()=>{
    if(!alive()||session.recovering)return;
    if(session.freshTries>=2){ fallback('This SoundCloud stream kept failing — switching to the SoundCloud widget.'); return; }
    session.recovering=true; session.freshTries++;
    const at=(a.currentTime>0.5)?a.currentTime:(session.lastTime||0);
    const started=session.startedReported;
    const nextUrl=await resolveFreshHls(t);
    if(!alive())return;
    if(!nextUrl){
      session.recovering=false; session.lastAdvance=Date.now();
      if(session.freshTries>=2)fallback('This SoundCloud stream kept failing — switching to the SoundCloud widget.');
      return;
    }
    if(nextUrl.toLowerCase().includes('.m3u8')){
      startHls(t,nextUrl,at,{freshTries:session.freshTries,started});
    } else {
      destroyHls();
      a.src=nextUrl; a.playbackRate=speed; if(at>0.5){ try{ a.currentTime=at; }catch(e){} }
      try{ await a.play(); }catch(e){ playing=false; $('#playBtn').innerHTML=icon('play'); }
    }
  };
  const hls=new Hls({
    enableWorker:true,
    lowLatencyMode:false,
    backBufferLength:20,
    maxBufferLength:30,
    maxMaxBufferLength:60,
    maxBufferSize:30*1000*1000,
    startFragPrefetch:true,
    manifestLoadingTimeOut:12000,
    manifestLoadingMaxRetry:3,
    manifestLoadingRetryDelay:400,
    levelLoadingTimeOut:12000,
    levelLoadingMaxRetry:4,
    levelLoadingRetryDelay:400,
    fragLoadingTimeOut:20000,
    fragLoadingMaxRetry:6,
    fragLoadingRetryDelay:500
  });
  session.hls=hls; window.__relaxHls=hls;
  session.onTime=()=>{ if(!alive())return; if(a.currentTime>session.lastTime+0.05||session.lastTime===0){ session.lastTime=a.currentTime; session.lastAdvance=Date.now(); if(session.stallTries>0)session.stallTries=0; } };
  a.addEventListener('timeupdate',session.onTime);
  hls.on(Hls.Events.ERROR,(_ev,data)=>{
    if(!alive()||!data||!data.fatal)return;
    if(data.type==='networkError'||data.type===Hls.ErrorTypes?.NETWORK_ERROR){
      session.netTries++;
      if(session.netTries<=2){ try{ hls.startLoad(); }catch(e){} return; }
      freshResolve();
    } else if(data.type==='mediaError'||data.type===Hls.ErrorTypes?.MEDIA_ERROR){
      session.mediaTries++;
      if(session.mediaTries<=2){ try{ hls.recoverMediaError(); }catch(e){} return; }
      freshResolve();
    } else { freshResolve(); }
  });
  hls.on(Hls.Events.MANIFEST_PARSED,()=>{
    if(!alive())return;
    session.manifestReady=true;
    try{ a.playbackRate=speed; }catch(e){}
    if(resumeAt>0.5){ try{ a.currentTime=resumeAt; }catch(e){} }
    try{ a.play().then(()=>{ if(alive())finish(); }).catch(()=>{}); }catch(e){}
  });
  hls.on(Hls.Events.FRAG_BUFFERED,()=>{ if(alive()){ session.lastAdvance=Date.now(); } });
  hls.on(Hls.Events.FRAG_LOADED,()=>{ if(alive()){ session.lastAdvance=Date.now(); } });
  hls.on(Hls.Events.MEDIA_ATTACHED,()=>{ if(!alive())return; try{ hls.loadSource(url); }catch(e){ freshResolve(); } });
  try{ hls.attachMedia(a); }catch(e){ freshResolve(); return; }
  session.watchdog=setInterval(()=>{
    if(!alive()||a.paused||a.ended||embedActive||session.recovering)return;
    if(Date.now()-session.lastAdvance<12000)return;
    session.lastAdvance=Date.now();
    session.stallTries=(session.stallTries||0)+1;
    if(session.stallTries===1){
      try{ hls.startLoad(); }catch(e){}
      try{ a.play().catch(()=>{}); }catch(e){}
    } else if(session.stallTries===2){
      freshResolve();
    } else {
      fallback('This SoundCloud stream stalled — switching to the SoundCloud widget.');
    }
  },4000);
  playing=true; const pb=$('#playBtn'); if(pb)pb.innerHTML=icon('pause');
  syncPresence(true);
}
function wireAudioControls(){
  $('#seek').addEventListener('input',e=>{ const a=audio(); if(a.duration)a.currentTime=(e.target.value/1000)*a.duration; });
  $('#seek').addEventListener('change',()=>syncPresence(true));
  $('#volume').addEventListener('input',e=>setVolume(e.target.value));
  ['#eqBass','#eqMid','#eqTreble'].forEach((sel,i)=>{const el=$(sel);if(el)el.addEventListener('input',()=>{ if(!srcNode){ const a=audio(); if(a.getAttribute('src')){ const plan=playbackPlan(a.src,queue[index]); if(plan.mode==='graph'){ prepareAudio(a.src,queue[index]); } } } setEQ(['bass','mid','treble'][i],el.value); });});
  const balEl=$('#eqBalance'); if(balEl){ const savedBal=parseFloat(localStorage.getItem('relax.balance'))||0; balEl.value=savedBal; balEl.addEventListener('input',()=>setBalance(balEl.value)); }
  const mqEl=$('#eqMaxQ'); if(mqEl)mqEl.addEventListener('change',()=>{ if(!!settings.max_quality!==mqEl.checked)toggleMaxQuality(); });
}
function wireAudio(){ wireAudioElement(audio()); wireAudioControls(); }
function syncPlayerHeight(){ const p=document.getElementById('player'); if(p)document.documentElement.style.setProperty('--player-h',Math.ceil(p.getBoundingClientRect().height)+'px'); }

function esc(s){return String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));}

// keyboard shortcuts
document.addEventListener('keydown',e=>{
  const tag=(e.target&&e.target.tagName)||''; const typing=tag==='INPUT'||tag==='SELECT'||tag==='TEXTAREA'||(e.target&&e.target.isContentEditable);
  if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){ e.preventDefault(); document.getElementById('q')?.focus(); return; }
  if(e.key==='Escape'&&e.target&&e.target.id==='q'){ e.preventDefault(); clearSearch(); return; }
  if(typing)return;
  if(e.key==='/'||e.key==='c'){ e.preventDefault(); if(e.key==='/')document.getElementById('q')?.focus(); else clearSearch(); return; }
  if(e.code==='Space'){ if(tag==='BUTTON'||tag==='A')return; e.preventDefault(); togglePlay(); }
  if(e.key==='ArrowRight')next(); if(e.key==='ArrowLeft')prev(); if(e.key.toLowerCase()==='m')toggleMute();
});

// ---------- init ----------
(async function init(){
  if(isAndroidApp())document.body.classList.add('android-app');
  localStorage.removeItem('relax.user'); // legacy local account removed — cloud account only
  if(!localStorage.getItem('relax.first_run_unix'))localStorage.setItem('relax.first_run_unix',String(Math.floor(Date.now()/1000)));
  const preTheme=localStorage.getItem('relax.theme'); if(preTheme)applyTheme(preTheme); applyCustom(); // locally-cached appearance applies instantly, no login needed
  settings=await api('/api/settings');
  const savedTheme=localStorage.getItem('relax.theme')||(settings.theme==='light'?'light':'dark');
  applyTheme(savedTheme);applyCustom();
  $('#noAdBtn').classList.toggle('on',!!settings.no_ad_mode);
  if(!localStorage.getItem('relax.onboarded')&&!settings.onboarding_done)$('#onboarding').hidden=false;
  if(settings.onboarding_done&&!localStorage.getItem('relax.tutorial_done_v2'))localStorage.setItem('relax.tutorial_done_v2','1'); // returning users: never show the first-run flow
  if(!settings.onboarding_done)frStart(); // brand-new installs only
  const oauthParam=new URLSearchParams(location.search).get('oauth');
  if(oauthParam){ history.replaceState(null,'',location.pathname); setTimeout(()=>{ go('settings'); setTimeout(()=>settingsTab('sources',{scrollTo:'connectionsCard'}),100); notify(oauthParam==='done'?'Provider signed in — press Test to verify your connection.':'Sign-in was cancelled or did not finish. Press Login to try again.',oauthParam==='done'); },350); }
  checkForUpdates(true); // read-only check once per app start; installing is always manual; no polling
  loadSoundPrefs();wireAudio();installEmbedListener();{ const sv=parseFloat(localStorage.getItem('relax.volume')); if(!isNaN(sv)){ const ve=document.getElementById('volume'); if(ve)ve.value=sv; setVolume(sv); } }setAutoplay(autoplayOn);setSpeed(speed);{ const ss=document.getElementById('speed'); if(ss)ss.value=String(speed); const ll=document.getElementById('lyrLang'); if(ll)ll.value=lyricsLang; const lm=document.getElementById('lyrMode'); if(lm){ lm.value=lyricsMode; lm.style.display=lyricsLang==='orig'?'none':''; } }syncPlayerHeight();window.addEventListener('resize',syncPlayerHeight);if(window.ResizeObserver)new ResizeObserver(syncPlayerHeight).observe($('#player'));refreshFavorites();loadFollows();loadForYou('foryou');loadProviders();loadSettingsUI();
  document.querySelectorAll('#view-settings input, #view-settings select').forEach(el=>{ el.addEventListener('input',e=>persistAppearanceLocal(e.target.id)); el.addEventListener('change',e=>persistAppearanceLocal(e.target.id)); });
  $('#searchBtn').onclick=search;$('#q').addEventListener('keydown',e=>{if(e.key==='Enter')search();});
  $('#noAdBtn').onclick=()=>setNoAd(!$('#noAdBtn').classList.contains('on'));
  $('#themeBtn').onclick=async()=>{ const cur=document.documentElement.getAttribute('data-theme'); const t=cur==='liquid-glass'?'dark':(cur==='dark'||cur==='midnight'||cur==='green'||cur==='solarized-dark'||cur==='high-contrast')?'liquid-glass':'dark'; applyTheme(t);localStorage.setItem('relax.theme',t);applyCustom();await api('/api/settings',{method:'POST',headers:H,body:'theme='+t}); };
  $('#accountBtn').onclick=()=>{ go('settings'); setTimeout(()=>settingsTab('cloud',{scrollTo:'cloudCard'}),60); };
  // Shared Relax links: open + play when the app is launched with ?track= or #track=.
  const initialShare=sharePayloadFromLocation();
  if(initialShare)setTimeout(()=>handleSharedLink(initialShare),500);
  window.addEventListener('hashchange',()=>{ const p=sharePayloadFromLocation(); if(p)handleSharedLink(p); });
  window.addEventListener('popstate',()=>{ const p=sharePayloadFromLocation(); if(p)handleSharedLink(p); });
})();

// PWA service worker (caches app shell only; not provider streams)
if('serviceWorker' in navigator){window.addEventListener('load',()=>navigator.serviceWorker.register('/sw.js').catch(()=>{}));}
