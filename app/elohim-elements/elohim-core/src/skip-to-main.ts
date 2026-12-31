/**
 * Move the keyboard to the page's main region when a skip link is pressed. The
 * link's own address resolves against `<base href>` and would leave the page,
 * so it is never followed, even when there is no main region to go to.
 */
export function skipToMain(event: Event, id: string, root: Document | ShadowRoot = document): void {
  event.preventDefault();
  const main =
    root.getElementById(id) ??
    document.getElementById(id) ??
    document.querySelector<HTMLElement>('main, [role="main"]');
  if (!main) return;
  if (!main.hasAttribute('tabindex')) main.setAttribute('tabindex', '-1');
  main.focus();
}
