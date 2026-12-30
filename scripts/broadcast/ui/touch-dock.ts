// FlexLayout consumes HTML drag events. Touch browsers otherwise require a
// long press (and some start text selection instead). Let FlexLayout do the
// hit testing, drop guides and model updates for both input methods.
export function touchDock(host: HTMLElement) {
  let touch: { tab: HTMLElement; id: number; x: number; y: number; data?: DataTransfer } | undefined;
  const send = (target: HTMLElement, event: PointerEvent, type: string) =>
    target.dispatchEvent(new DragEvent(type, {
      bubbles: true, cancelable: true, clientX: event.clientX, clientY: event.clientY,
      dataTransfer: touch?.data,
    }));
  function start(event: PointerEvent) {
    if (event.pointerType !== 'touch' || !event.isPrimary || !(event.target instanceof Element)) return;
    const tab = event.target.closest<HTMLElement>('.flexlayout__tab_button, .flexlayout__border_button');
    if (!tab || event.target.closest('button, input, select, .flexlayout__tab_button_trailing')) return;
    touch = { tab, id: event.pointerId, x: event.clientX, y: event.clientY };
  }
  function move(event: PointerEvent) {
    if (!touch || event.pointerId !== touch.id) return;
    if (!touch.data) {
      if (Math.hypot(event.clientX - touch.x, event.clientY - touch.y) < 9) return;
      if (typeof DataTransfer !== 'function' || typeof DragEvent !== 'function') return;
      touch.data = new DataTransfer();
      touch.tab.setPointerCapture(touch.id);
      if (!send(touch.tab, event, 'dragstart')) {
        touch = undefined;
        return;
      }
      send(touch.tab, event, 'dragenter');
    }
    event.preventDefault();
    send(touch.tab, event, 'dragover');
  }
  function end(event: PointerEvent) {
    if (!touch || event.pointerId !== touch.id) return;
    if (touch.data) {
      const tab = touch.tab;
      const rect = host.getBoundingClientRect();
      if (event.type === 'pointerup' && event.clientX >= rect.left && event.clientX <= rect.right &&
          event.clientY >= rect.top && event.clientY <= rect.bottom) send(tab, event, 'drop');
      send(tab, event, 'dragend');
      document.body.classList.remove('rr-dragging-tab');
    }
    touch = undefined;
  }
  host.addEventListener('pointerdown', start, true);
  host.addEventListener('pointermove', move, true);
  host.addEventListener('pointerup', end, true);
  host.addEventListener('pointercancel', end, true);
  return () => {
    host.removeEventListener('pointerdown', start, true);
    host.removeEventListener('pointermove', move, true);
    host.removeEventListener('pointerup', end, true);
    host.removeEventListener('pointercancel', end, true);
  };
}
