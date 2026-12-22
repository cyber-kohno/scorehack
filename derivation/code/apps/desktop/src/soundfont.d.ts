declare module 'soundfont-player' {
  type Player = {
    play(note: string | number, when: number, options: { duration: number; gain: number }): unknown
    stop(): unknown
  }
  const Soundfont: {
    instrument(context: AudioContext, name: string): Promise<Player>
  }
  export default Soundfont
}
