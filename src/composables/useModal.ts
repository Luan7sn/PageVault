import { ref } from 'vue'
import { t } from './useI18n'

export interface ModalSupportAction {
  label: string
  url: string
}

export interface ModalOptions {
  title?: string
  message: string
  confirmText?: string
  showCancel?: boolean
  cancelText?: string
  supportNote?: string
  supportActions?: ModalSupportAction[]
}

/**
 * Single modal controller shared by every screen that needs a confirmation or
 * an alert. `showModal` resolves with `true` when the user confirms the dialog
 * and with `false` when it is cancelled or dismissed.
 */
export function useModal() {
  const isOpen = ref(false)
  const options = ref<ModalOptions>({ message: '' })
  let resolvePromise: ((value: boolean) => void) | null = null

  async function showModal(newOptions: ModalOptions): Promise<boolean> {
    options.value = {
      confirmText: t('common.ok'),
      cancelText: t('common.cancel'),
      showCancel: false,
      supportNote: undefined,
      supportActions: undefined,
      ...newOptions
    }
    isOpen.value = true

    return new Promise<boolean>((resolve) => {
      resolvePromise = resolve
    })
  }

  function settle(value: boolean) {
    isOpen.value = false
    resolvePromise?.(value)
    resolvePromise = null
  }

  function handleConfirm() {
    settle(true)
  }

  function handleCancel() {
    settle(false)
  }

  return {
    isOpen,
    options,
    showModal,
    handleConfirm,
    handleCancel
  }
}