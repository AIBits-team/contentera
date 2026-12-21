import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { contenteraLoader } from '@contentera/client/astro';
import { posts } from '../../posts';

const url = process.env.CONTENTERA_URL;
if (!url) throw new Error('Set CONTENTERA_URL to the API origin');

export const collections = {
  posts: defineCollection({
    loader: contenteraLoader(posts(url)),
    schema: z.object({ title: z.string() })
  })
};
