<script setup lang="ts">
import { useContentera } from '@contentera/client/vue'
import { posts } from '../../../posts'

const { state, refresh } = useContentera(posts('/api'))
</script>

<template>
  <p v-if="state.loading" role="status">Loading…</p>
  <p v-else-if="state.error" role="alert">{{ state.error.message }}</p>
  <ul v-else>
    <li v-for="post in state.data" :key="post.id">{{ post.title }}</li>
  </ul>
  <button :disabled="state.loading" @click="refresh">Refresh</button>
</template>
