/* global AudioWorkletProcessor, sampleRate, registerProcessor */
// Input is mixed down to mono by the node. Browser audio graphs may run at
// 44.1 or 48 kHz. Integrate each 16 kHz interval, carrying phase across blocks.
class Capture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.buffer = new Float32Array(640);
    this.phase = this.sum = this.used = this.sent = 0;
    // Integer phase units avoid losing the final sample at 44.1 kHz.
    this.ratio = sampleRate;
    this.port.onmessage = ({ data }) => {
      if (data !== "flush" || this.closed) return;
      this.closed = true;
      if (this.used) this.port.postMessage(this.buffer.slice(0, this.used));
      // FIFO: all complete batches and the partial tail precede this marker.
      this.port.postMessage(null);
    };
  }
  process(inputs) {
    if (this.closed) return false;
    const input = inputs[0]?.[0];
    if (!input) return true;
    for (const sample of input) {
      let left = 16000;
      while (left > 0) {
        const weight = Math.min(left, this.ratio - this.phase);
        this.phase += weight;
        this.sum += sample * weight;
        left -= weight;
        if (this.phase >= this.ratio) {
          this.buffer[this.used++] = Math.max(-1, Math.min(1, this.sum / this.ratio));
          this.phase = this.sum = 0;
          if (this.used === this.buffer.length) {
            this.port.postMessage(this.buffer);
            this.used = 0;
            if (++this.sent === 125) {
              this.closed = true;
              return false;
            }
          }
        }
      }
    }
    return true;
  }
}
registerProcessor("hookecho-ptt", Capture);
