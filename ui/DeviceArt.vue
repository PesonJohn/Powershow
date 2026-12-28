<script setup lang="ts">
import { useId } from 'vue'
import type { Device } from './device'
defineProps<{ device: Device }>()
const id=useId()
const metal = 'url(#' + id + '-metal)'
const face = 'url(#' + id + '-face)'
const pad = 'url(#' + id + '-pad)'
</script>

<template>
  <svg class="hardware" aria-hidden="true" viewBox="0 0 114 100" fill="none" stroke-linejoin="round" stroke-linecap="round">
    <defs>
      <linearGradient :id="id+'-metal'" x1="0" x2=".87" y1="0" y2="1">
        <stop stop-color="#849197"/><stop offset=".4" stop-color="#424f56"/><stop offset="1" stop-color="#18242b"/>
      </linearGradient>
      <linearGradient :id="id+'-face'" x1=".1" x2=".86" y1="0" y2=".85">
        <stop stop-color="#75828a"/><stop offset=".3" stop-color="#526068"/><stop offset="1" stop-color="#2b383f"/>
      </linearGradient>
      <linearGradient :id="id+'-pad'" x1="0" x2=".92" y1="0" y2=".75">
        <stop stop-color="#424e56"/><stop offset=".6" stop-color="#18232a"/><stop offset="1" stop-color="#0a1318"/>
      </linearGradient>
    </defs>
    <g v-if="device.kind==='鼠标'" transform="rotate(23 55 50)">
      <rect x="27" y="20" width="8" height="46" rx="4" fill="#1c292f"/>
      <path d="M27 54Q24 7 55 7C80 6 85 19 85 47C85 79 76 94 54 94S25 76 27 54" :fill="pad"/>
      <path d="M28 45Q26 8 53 7C79 5 81 20 81 46L79 64C77 80 68 89 53 89Q28 89 28 58Z" :fill="face" stroke="#26343d"/>
      <path d="M28 45Q40 40 49 41Q53 44 57 41Q70 39 81 45M53 8V44" stroke="#14232b" stroke-width="1.6"/>
      <rect x="48" y="15" width="10" height="25" rx="5" fill="#19262e"/>
      <rect x="50" y="18" width="6" height="15" rx="3" fill="#a0b2b7"/>
      <path d="M31 34Q32 14 48 11" stroke="#93a1a8"/>
      <path d="M27 39V53M27 57V64" stroke="#96a1a5" stroke-width="2"/>
      <path d="M55 62l-7 9h5l-2 7 8-10h-5z" fill="#7ee7c1"/>
    </g>
    <g v-else-if="device.kind==='耳机' && /AP2|PILL|buds|pods/i.test(device.name)">
      <g v-for="n in 2" :key="n" :transform="n===1?'rotate(-15 34 50)':'translate(114 7) scale(-1 1) rotate(-15 34 50)'">
        <path d="M22 39Q18 20 38 17C57 15 60 36 49 46L39 52L38 80Q29 87 24 79Z" :fill="metal"/>
        <ellipse cx="46" cy="32" rx="10" ry="12" :fill="pad"/>
        <rect x="27" y="28" width="6" height="13" rx="3" fill="#142126"/>
        <path d="M28 54L29 76" stroke="#a2acb1" stroke-width="2"/>
      </g>
    </g>
    <g v-else-if="device.kind==='耳机'" transform="rotate(8 57 50)">
      <path d="M17 60C7 -5 102 -9 96 58" stroke="#17232a" stroke-width="11"/>
      <path d="M17 58C7 -5 102 -8 96 57" stroke="#69787f" stroke-width="5"/>
      <path d="M25 28Q55 -2 85 25" stroke="#324148" stroke-width="12"/>
      <path d="M23 24Q54 -5 84 20" stroke="#7a8a92" stroke-width="3"/>
      <g v-for="n in 2" :key="n" :transform="n===1?'rotate(-12 29 65)':'translate(114 0) scale(-1 1) rotate(-12 29 65)'">
        <rect x="24" y="43" width="23" height="46" rx="11" :fill="pad"/>
        <rect x="12" y="43" width="23" height="46" rx="11" :fill="metal"/>
        <rect x="11" y="48" width="18" height="35" rx="9" fill="#26353d" stroke="#869297"/>
        <path d="M20 58v13" stroke="#7ae8c1" stroke-width="2"/>
      </g>
      <path d="M13 70Q6 96 42 94" stroke="#24333a" stroke-width="4"/><path d="M38 94h10" stroke="#43565e" stroke-width="7"/>
    </g>
    <g v-else-if="device.kind==='键盘'" transform="rotate(-12 57 50)">
      <rect x="3" y="25" width="108" height="57" rx="6" fill="#172229"/>
      <rect x="3" y="22" width="108" height="55" rx="5" :fill="metal" stroke="#25333d"/>
      <g v-for="row in 5" :key="row">
        <rect v-for="col in 10" :key="col" :x="8+(col-1)*10" :y="27+(row-1)*9.5" width="8" height="7.6" rx="1.5" stroke="#243137" stroke-width=".7" :fill="row===1&&col===1?'#78e2b9':row===1||col===10?'#91a1a7':'#c4cdd1'"/>
      </g>
      <rect x="28" y="65" width="48" height="7.6" rx="1.8" fill="#dae1e4" stroke="#243137"/>
    </g>
    <g v-else-if="device.kind==='手柄'" transform="rotate(-9 57 50)">
      <path d="M8 68L17 34Q22 17 41 23H72Q90 17 97 34L106 70Q109 96 87 82L73 66H40L26 82Q4 96 8 68Z" :fill="pad"/>
      <path d="M8 63L17 31Q22 14 41 20H72Q90 14 97 31L106 65Q109 89 88 77L73 61H40L26 77Q4 89 8 63Z" :fill="face"/>
      <circle cx="33" cy="36" r="10" :fill="pad" stroke="#849299"/>
      <circle cx="67" cy="53" r="9" :fill="pad" stroke="#849299"/>
      <path d="M38 53h13M44.5 46v14" stroke="#1d262b" stroke-width="5"/>
      <circle cx="78" cy="35" r="3.5" fill="#acb9bf"/><circle cx="86" cy="43" r="3.5" fill="#81dfba"/>
      <circle cx="86" cy="27" r="3.5" fill="#f4c36b"/><circle cx="94" cy="35" r="3.5" fill="#a4b4bb"/>
    </g>
    <g v-else>
      <rect x="23" y="14" width="68" height="74" rx="21" :fill="metal"/>
      <path d="M38 40q19-17 38 0M45 50q12-10 24 0M55 61h4" stroke="#9ef9d4" stroke-width="5"/>
    </g>
  </svg>
</template>
