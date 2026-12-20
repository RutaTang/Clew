<script setup lang="ts">
import { ref } from "vue";
import Row from "./Row.vue";

const count = ref(0);
const add = (by: number) => {
  count.value += by;
};
function reset() {
  add(-count.value);
}
</script>

<template>
  <Row :count="count" @click="reset" />
</template>
