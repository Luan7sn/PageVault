<script setup lang="ts">
/**
 * One labelled row of the metadata form: label on the left, control on the
 * right and, when the row has one, an action button after the control.
 * Keeping it here means the form itself only lists its fields.
 */
defineProps<{
  label: string
  forId?: string
  /** Narrows the control (page count, status). */
  compact?: boolean
}>()
</script>

<template>
  <div class="gap-4 sm:flex">
    <div class="mt-2 mb-1 shrink-0 sm:mb-0 sm:w-32 sm:text-right">
      <label :for="forId" class="font-semibold text-zinc-300">{{ label }}</label>
    </div>

    <div :class="compact ? 'flex-1 sm:max-w-[12rem]' : 'min-w-0 flex-1'">
      <slot />
    </div>

    <div v-if="$slots.action" class="flex items-center">
      <slot name="action" />
    </div>
  </div>
</template>
