### Fixed

- **Pictures from Instagram, X, Facebook and other social sites download more often** (MDM Plus): a pasted link or one typed in Add URL carries no cookies, and gallery-dl was then refused by the sites that show their pictures only to someone signed in. It now reads the cookies of the browser chosen in Options → Sites Logins → Cookies for video sites, as yt-dlp does for videos, for Instagram, X, Facebook, Threads, TikTok, Pinterest, Reddit, Tumblr, Pixiv, DeviantArt and Bluesky; never for a private window's download, nor when the browser's add-on sent its own cookies.
