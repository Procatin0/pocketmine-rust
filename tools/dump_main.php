<?php
$phar = new Phar('plugins/azvanillamobs-1.0.0.phar');
$content = $phar['src/BeeAZ/AZVanillaMobs/Main.php']->getContent();
$pos = strpos($content, '$eggMapping = [');
$pos2 = strpos($content, '];', $pos);
echo substr($content, $pos2, 1500);
