import type { APIRoute } from 'astro';
import { readFile } from 'node:fs/promises';
import sharp from 'sharp';

export function getStaticPaths() {
  return [
    { params: { asset: 'assets/logo.svg' }, props: { source: '../assets/brand/logo.svg' } },
    { params: { asset: 'assets/terminal-commands.webp' }, props: { source: '../docs/screenshot/terminal-commands.webp' } },
    ...['home', 'video-player', 'theater-mode', 'settings'].flatMap((name) => {
      const props = { source: `../docs/screenshot/${name}.webp` };
      return [
        { params: { asset: `assets/${name}.webp` }, props },
        { params: { asset: `screenshots/${name}.png` }, props },
      ];
    }),
  ];
}

export const GET: APIRoute = async ({ params, props }) => {
  const png = params.asset!.endsWith('.png');
  const data = png ? await sharp(props.source).png().toBuffer() : await readFile(props.source);
  const type = png ? 'png' : props.source.endsWith('.svg') ? 'svg+xml' : 'webp';
  return new Response(new Uint8Array(data), { headers: { 'Content-Type': `image/${type}` } });
};
