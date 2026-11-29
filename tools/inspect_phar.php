<?php
$phar = new Phar('plugins/azvanillamobs-1.0.0.phar');
foreach (new RecursiveIteratorIterator($phar) as $file) {
    echo $file->getPathname() . PHP_EOL;
}
