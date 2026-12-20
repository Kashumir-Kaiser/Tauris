import { layout, type LayoutRequest } from './layout'

self.onmessage = (event: MessageEvent<LayoutRequest>) => {
  self.postMessage(layout(event.data))
}
