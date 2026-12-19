import '@angular/compiler';
import { Component, provideZonelessChangeDetection } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { injectContentera } from '@contentera/client/angular';
import { posts } from '../posts';

@Component({
  selector: '#app',
  standalone: true,
  template: `
    <h1>Articles</h1>
    @if (articles.state().error; as error) { <p role="alert">{{ error.message }}</p> }
    <ul>@for (post of articles.state().data; track post.id) { <li>{{ post.title }}</li> }</ul>
    <button (click)="articles.refresh()" [disabled]="articles.state().loading">Refresh</button>
  `
})
class Articles {
  readonly articles = injectContentera(posts('/api'));
}

void bootstrapApplication(Articles, { providers: [provideZonelessChangeDetection()] });
