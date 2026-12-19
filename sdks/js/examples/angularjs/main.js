import 'angular/angular.js';
import { bindContentera } from '@contentera/client/angularjs';
import { posts } from '../posts';

const angular = globalThis.angular;
angular.module('articles', []).controller('Articles', ['$scope', function ($scope) {
  this.query = bindContentera($scope, posts('/api'));
}]);
angular.bootstrap(globalThis.document.getElementById('app'), ['articles']);
