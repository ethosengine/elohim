import { ElohimIcon } from './elohim-icon.js';

// Defines <elohim-icon> and nothing else, for a page that draws icons and uses no other shared
// element: './register' brings every element of this package with it.
if (!customElements.get('elohim-icon')) {
  customElements.define('elohim-icon', ElohimIcon);
}
