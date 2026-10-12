<script setup lang="ts">
/**
 * One field of the metadata form: the label sits on top of the control and both
 * take the row full width, so the eye never has to jump sideways to find the
 * input. An optional `action` slot renders a secondary button under the control.
 * Keeping it here means the form itself only lists its fields.
 */
defineProps<{
  label: string
  forId?: string
}>()
</script>

<template>
  <div class="flex flex-col gap-1.5">
    <label :for="forId" class="text-sm font-medium text-zinc-300">{{ label }}</label>

    <slot />

    <div v-if="$slots.action" class="flex flex-wrap items-center gap-2">
      <slot name="action" />
    </div>

    <p v-if="$slots.hint" class="field-hint">
      <slot name="hint" />
    </p>
  </div>
</template>
