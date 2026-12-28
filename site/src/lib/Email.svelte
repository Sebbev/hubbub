<script lang="ts">
	import { support } from '#lib/site.js';
</script>

<!-- Cloudflare hides addresses from anyone without JavaScript unless these comments are there. -->
<!-- eslint-disable svelte/no-at-html-tags -->
{@html '<!--email_off-->'}<a href="mailto:{support}">{support}</a>{@html '<!--/email_off-->'}
