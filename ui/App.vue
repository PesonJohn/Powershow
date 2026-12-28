<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch, nextTick } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Zap, RefreshCw, Settings, Radio, Bluetooth, Clock3, WifiOff,
  ChevronRight, Monitor, Moon, Sun, X, ArrowUp, ArrowDown, Check, Bell, Power,
  BatteryCharging, CircleAlert, Pencil, Cable } from '@lucide/vue'
import DeviceArt from './DeviceArt.vue'
import type { Device, Snapshot } from './device'

const state=ref<Snapshot>({devices:[],busy:true,startup:false,alerts:true,failed:false,updated:0,version:''})
const tab=ref(0)
const selected=ref('')
const dialog=ref<HTMLDialogElement>()
const editor=ref<HTMLInputElement>()
const editing=ref(false)
const draft=ref('')
const error=ref('')
const theme=ref(localStorage.getItem('theme') || 'system')
const themes=[['system','跟随系统',Monitor],['light','浅色',Sun],['dark','深色',Moon]] as const
watch(theme,v=>{document.documentElement.dataset.theme=v;localStorage.setItem('theme',v)},{immediate:true})
function load<T>(key:string, fallback:T):T {
  try { return JSON.parse(localStorage.getItem(key) ?? 'null') ?? fallback } catch {return fallback}
}
const aliases=ref(load<Record<string,string>>('aliases',{}))
const order=ref(load<string[]>('order',[]))
const name=(d:Device)=>aliases.value[d.id]||d.name
function rank(id:string){const n=order.value.indexOf(id);return n<0?Infinity:n}
const devices=computed(()=>[...state.value.devices].sort((a,b)=>rank(a.id)-rank(b.id)))
const current=computed(()=>devices.value.find(d=>d.id===selected.value))
const matches=[(_:Device)=>true,(d:Device)=>d.status==='live',(d:Device)=>d.status==='offline']
const visible=computed(()=>devices.value.filter(matches[tab.value]))
const tabs=['全部设备','电量可读','未连接']
const stamp=computed(()=>state.value.updated?new Date(state.value.updated*1000).toLocaleTimeString('zh-CN',{hour12:false}):'')
function open(id:string){
  selected.value=id; editing.value=false
  dialog.value?.showModal()
}
function startEdit(){
  draft.value=current.value?name(current.value):''
  editing.value=true
  nextTick(()=>editor.value?.select())
}
function save(){
  if(!current.value)return
  const value=draft.value.trim()
  if(!value || value===current.value.name)delete aliases.value[selected.value]
  else aliases.value[selected.value]=value
  localStorage.setItem('aliases',JSON.stringify(aliases.value))
  editing.value=false
}
function move(delta:number){
  const ids=devices.value.map(d=>d.id)
  const i=ids.indexOf(selected.value)
  if(i<0||!ids[i+delta])return
  ids.splice(i,1); ids.splice(i+delta,0,selected.value)
  order.value=[...ids,...order.value.filter(k=>!ids.includes(k))]
  localStorage.setItem('order',JSON.stringify(order.value))
}
const dateTime=(t:number)=>new Date(t*1000).toLocaleString('zh-CN',{hour12:false})
async function send(action:'ready'|'refresh'|'toggleStartup'|'toggleAlerts'){
  try {await invoke('dispatch',{action})}
  catch {error.value='后台通信失败，请关闭窗口后重试。'}
}
function keys(e:KeyboardEvent){
  if(e.key==='F5'||(e.ctrlKey&&e.key.toLowerCase()==='r')){
    e.preventDefault()
    if(!state.value.busy)send('refresh')
  }else if(e.key==='Escape'&&!dialog.value?.open)getCurrentWindow().close()
}
let stop:(()=>void)|undefined
onMounted(async()=>{
  window.addEventListener('keydown',keys)
  stop=await listen<Snapshot>('snapshot',({payload})=>{
    state.value=payload
    error.value=payload.failed?'设备扫描失败，请点击刷新重试。':''
  })
  await send('ready')
})
onUnmounted(()=>{stop?.();window.removeEventListener('keydown',keys)})
</script>

<template>
  <header class="flex items-center">
    <div class="logo"><Zap :size="23" stroke-width="2.2" fill="currentColor"/></div>
    <b class="brand">PowerShow</b>
    <div class="flex items-center gap-2 ml-auto">
      <span class="sync" aria-live="polite">{{ state.busy?'正在刷新…':stamp?'检查于 '+stamp:'等待读取' }}</span>
      <button class="icon" aria-label="刷新设备" title="刷新设备 (F5)" :disabled="state.busy" @click="send('refresh')"><RefreshCw :class="{spin:state.busy}"/></button>
      <button class="icon" aria-label="应用设置" title="应用设置" @click="open('settings')"><Settings/></button>
    </div>
  </header>
  <main>
    <div class="toolbar flex items-center justify-between">
      <h1>我的设备<span>{{ devices.length }}</span></h1>
      <nav class="flex" aria-label="设备筛选">
        <button v-for="(title,i) in tabs" :key="i" :aria-pressed="tab===i" @click="tab=i">{{title}}<span v-if="i">{{devices.filter(matches[i]).length}}</span></button>
      </nav>
    </div>
    <p v-if="error" class="warning" role="alert">{{error}}</p>
    <div v-if="visible.length" class="grid devices">
      <button v-for="d in visible" :key="d.id" class="device" :class="[d.status,{low:d.low}]" @click="open(d.id)">
        <div class="visual flex items-center justify-between">
          <DeviceArt :device="d"/>
          <div v-if="d.level!==null" class="gauge" :class="{estimated:d.estimated}" :title="d.caption">
            <svg viewBox="0 0 100 100" aria-hidden="true">
              <circle cx="50" cy="50" r="43" class="track"/>
              <circle cx="50" cy="50" r="43" pathLength="100" :stroke-dasharray="d.level+' 100'" transform="rotate(-90 50 50)"/>
            </svg>
            <strong><small v-if="d.estimated">约 </small>{{d.level}}<small>%</small></strong>
          </div>
          <div v-else-if="d.status==='live'" class="step-reading">
            <strong>{{d.value}}</strong><small>电量档位</small>
          </div>
          <div v-else class="unavailable">
            <span class="status"><component :is="d.status==='offline'?WifiOff:d.status==='connected'?Radio:d.status==='timeout'?Clock3:CircleAlert" :size="14"/>{{d.value}}</span>
            <small v-if="d.caption!=='暂无电量记录'">{{d.caption}}</small>
          </div>
        </div>
        <div class="flex items-center gap-2">
          <strong class="title truncate" :title="name(d)">{{name(d)}}</strong><ChevronRight class="ml-auto shrink-0" :size="16"/>
        </div>
        <div class="meta flex items-center gap-2">
          <component :is="d.source==='蓝牙'?Bluetooth:d.source==='USB'?Cable:Radio" :size="15"/>
          {{d.source}}<i/>{{d.kind}}
          <span v-if="d.charging" class="charge flex items-center gap-1 ml-auto"><BatteryCharging :size="16"/>充电中</span>
          <span v-else-if="d.charge==='已充满'" class="charge ml-auto">已充满</span>
        </div>
      </button>
    </div>
    <div v-else class="empty"><Radio :size="36"/>{{state.busy?'正在查找无线设备…':tab===0?'暂未发现无线设备':tab===1?'暂无可读电量':'暂无未连接设备'}}</div>
  </main>
  <footer class="flex items-center gap-2"><i/>后台监测中<span class="ml-auto">每 5 分钟刷新</span><span class="divider"/>低电量提醒{{state.alerts?' · 20%':'已关闭'}}</footer>
  <dialog ref="dialog" @click.self="dialog?.close()" @close="selected=''">
    <section>
      <div class="flex items-center justify-between dialog-heading">
        <h2>{{selected==='settings'?'应用设置':'设备详情'}}</h2>
        <button class="close" aria-label="关闭" @click="dialog?.close()"><X :size="19"/></button>
      </div>
      <template v-if="selected==='settings'">
        <h3>外观</h3>
        <div class="themes flex gap-2">
          <button v-for="[id,title,icon] of themes" :key="id" :aria-pressed="theme===id" @click="theme=id"><component :is="icon" :size="17"/>{{title}}</button>
        </div>
        <button role="switch" :aria-checked="state.startup" class="setting" @click="send('toggleStartup')">
          <Power/><span>开机自启<small>登录 Windows 后仅在托盘运行</small></span><i/>
        </button>
        <button role="switch" :aria-checked="state.alerts" class="setting" @click="send('toggleAlerts')">
          <Bell/><span>低电量提醒<small>确认使用电池且不高于 20% 时提醒，回升至 25% 后重置</small></span><i/>
        </button>
        <p class="note">关闭窗口后继续监测。右键托盘图标可退出程序。</p>
        <p class="version">PowerShow · v{{state.version}} · {{state.localProfiles===null?'本地手柄规则无效，已使用内置库':state.localProfiles?'已载入 '+state.localProfiles+' 条手柄补充规则':'内置设备库'}}</p>
      </template>
      <template v-else-if="current">
        <div class="summary flex items-center gap-4">
          <DeviceArt :device="current"/>
          <div class="min-w-0 flex-1">
            <form v-if="editing" class="flex" @submit.prevent="save"><input ref="editor" maxlength="36" v-model="draft" placeholder="留空恢复默认名称" aria-label="设备名称"/><button class="close" aria-label="保存名称"><Check :size="18"/></button></form>
            <button v-else class="flex max-w-full items-center gap-2 text-left" title="重命名设备" @click="startEdit"><b class="truncate">{{name(current)}}</b><Pencil class="shrink-0" :size="15"/></button>
            <small>{{current.kind}} · {{current.source}}</small>
          </div>
        </div>
        <div class="reading flex items-center justify-between"><span>{{current.caption}}</span><b>{{current.value}}</b></div>
        <div v-if="current.status==='live'" class="measurement flex items-center justify-between">
          <span>{{current.precision}}</span>
          <span class="flex items-center gap-1"><BatteryCharging v-if="current.charging" :size="15"/>{{current.charge}}</span>
        </div>
        <p class="note">{{current.explain}}<template v-if="current.charge==='充电状态未知' || current.precision==='电量档位'"> 此读数不会触发低电量提醒。</template></p>
        <details :key="current.id" class="battery-report">
          <summary>电量报告<ChevronRight :size="16"/></summary>
          <dl>
            <div><dt>连接方式</dt><dd>{{current.source}}</dd></div>
            <div><dt>最近检查</dt><dd>{{state.failed?'检查失败':state.updated?dateTime(state.updated):'等待读取'}}</dd></div>
            <template v-if="current.status==='live'">
              <div><dt>电量来源</dt><dd>{{current.caption}}</dd></div>
              <div><dt>本次读数</dt><dd>{{current.value}} · {{current.precision}}</dd></div>
              <div><dt>充电状态</dt><dd>{{current.charge}}</dd></div>
            </template>
            <template v-else>
              <div><dt>本次结果</dt><dd>{{current.value}}</dd></div>
              <div><dt>上次读数</dt><dd v-if="current.report.history">{{current.report.history.value}} · {{dateTime(current.report.history.at)}}</dd><dd v-else>暂无记录</dd></div>
              <div v-if="current.report.system!==null"><dt>系统记录</dt><dd>{{current.report.system}}% · 时间未知</dd></div>
            </template>
            <div v-if="current.report.detail"><dt>接口信息</dt><dd>{{current.report.detail}}</dd></div>
          </dl>
        </details>
        <div class="actions flex items-center gap-2">
          <button class="icon" aria-label="设备上移" title="上移" :disabled="current===devices[0]" @click="move(-1)"><ArrowUp/></button>
          <button class="icon" aria-label="设备下移" title="下移" :disabled="current===devices.at(-1)" @click="move(1)"><ArrowDown/></button>
          <button class="refresh ml-auto" :disabled="state.busy" @click="send('refresh')"><RefreshCw :class="{spin:state.busy}" :size="15"/>{{state.busy?'正在刷新':'刷新设备'}}</button>
        </div>
      </template>
    </section>
  </dialog>
</template>
